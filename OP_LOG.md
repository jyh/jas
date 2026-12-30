# Operation Log — the transaction spine

> **History.** What jas does is now written in [specification/OP_LOG.md](specification/OP_LOG.md). Where the two disagree, that page is right.

> **Scope note (2026-07-22):** open or future work described in this document is re-scoped by the `five-port-parity` freeze to the active ports (Rust, Swift) plus the `workspace_interpreter/` reference — see `POLICY.md` §1. Completed work described four- or five-wide is historical fact as of the tag.

**Status:** design locked (2026-06-17); Increments 1, 2, 3a, 3b-A, 3b-B, the full
33-verb unification, the enforced `set_document` chokepoint, per-frame drag
coalescing, 3c-1 (id-primary flip), 3d (`OpWorld` trait + runtime layout
dispatcher), and **sibling-app panel/menu production routing** (Swift/OCaml/Python
gestures now journal through `op_apply`, native Delete/Cut journals uniformly in
all 4 apps) all **built + merged to main** at cross-language parity. Deferred:
3c-2/3/4 (collaboration), 3d-1's trait in the siblings — see §9. · **Implements:** `VISION.md` §10
critical-path item 2 ("the operation/transaction log formalized as the atomic,
reversible, summarizable unit") · **Relationship to other docs:** it is the `VISION.md`
§5 item 5 "operation log is the spine" foundation; it generalizes today's boolean+simplify undo
grouping; it is the generator language for the **recorded** provenance in
`LIVE_ELEMENTS.md`; and it carries the §6.9 versioning / collaboration substrate.

A naming note (as everywhere): this is a **vector illustration application**; we never
name a commercial product.

---

## 1. Why one structure

A single structure must serve **four** consumers — which is what makes it a spine, not
just better undo:

1. **undo/redo** — what exists today.
2. **capture/replay test fixtures** — record the seam once; replay across all apps;
   delete manual testing (`VISION.md` §9 regime 2).
3. **the AI action surface** — every change is a *named operation in the artist's
   vocabulary*, legible and summarizable, committed through the same gate as a human
   (`VISION.md` §6.1/§6.10): the AI has no privileged mutation path.
4. **versioning + future collaboration** — a version is a labeled point in the op
   stream; collaboration is merging op streams (`VISION.md` §6.9).

Get the record shape right once and all four fall out. Get it wrong and we pay a format
break across five apps and the whole fixture corpus.

---

## 2. The locked decisions

These five forks were decided (2026-06-17); the rest of this doc elaborates them.

| # | Fork | Decision |
|---|---|---|
| 1 | Source of truth | **Co-equal:** keep snapshot-undo as the O(1) *mechanism*; layer a typed Transaction **journal** on top; keep them honest with a **mandatory** per-fixture `replay == snapshot` gate. Not event-sourcing; not a passive sidecar. |
| 2 | Undo-law fixture migration | **Explicit reshape** of the snapshot/undo/redo-bearing fixtures into transaction-boundary form, landed in all four native harnesses **together** (auto-wrap is impossible — see §9). |
| 3 | Consolidation timing (`VISION.md` §11 "consolidate to one mutation path") | **Consolidate first, then journal.** Funnel *all* mutation through one enforced chokepoint *before* any recording, so the journal is complete by construction (no "this path isn't journaled yet" asterisk in canonical history). NOTE: the surface is ~148 `set_document` call sites across 13 files, not just the two effect runners (§9). |
| 4 | Op addressing | **Id-address operands + record `targets:[common.id]` from v1**; selection-relative ops keep working **and stay in the transaction verbatim** (selection is serialized Document state, so the byte-gate requires reproducing it — `targets` is additive metadata, not an op rewrite); defer only the full "ops take ids as primary args" rewrite. Recorded recipes (`LIVE_ELEMENTS.md`) break under input edits if ops are path-keyed, so this is load-bearing, not a merge nicety. |
| 5 | Scope: Flask + the third vocabulary | Flask pins **forward-replay + serialization only** — its client-side JS engine (`jas_flask/static/js/engine/`) has a `Model` with undo/generation but no native interactive editor driving transactions, and its `doc.snapshot` effect is a placeholder no-op (`effects.mjs`). The layout-op vocabulary (`apply_workspace_op`) folds under **one `Op` trait eventually** (tracked, not now), so a third op model does not entrench against `VISION.md` §5 item 1. Increments 1–3 journal **document** ops only; layout ops stay on `apply_workspace_op`. |

---

## 3. Where we are today (grounded)

- **Undo is whole-Document snapshots, not ops.** Each native Model owns
  `undo_stack`/`redo_stack` of full `Document` values (Rust/Swift/OCaml pair each with
  its `IdIndex`), capped at `MAX_UNDO = 100`. `snapshot()` clones the current document,
  trims, and clears redo; `undo`/`redo` swap whole states. There is **no recorded op or
  delta** anywhere in the runtime. Clones are cheap only because subtrees are `Rc`/CoW
  shared.
- **"Grouping" is a convention, not a bracket.** The boolean+simplify single-undo that
  `VISION.md` §10 names is achieved by calling the second mutation with
  `take_snapshot = false` so it does not push a second snapshot. No transaction object,
  no nesting, no group id.
- **An embryonic op-log already exists** — as the cross-language equivalence harness.
  `test_fixtures/operations/*.json` are JSON op-streams (`{"op":"move_selection",
  "dx":..,"dy":..}`) replayed by a per-app `apply_op` dispatcher (**~20 verbs** in the
  Rust document dispatcher — `snapshot`/`undo`/`redo` are themselves ops there) and
  byte-compared via `document_to_test_json`. (The layout `apply_workspace_op` and the
  algorithm hit-test dispatch are *separate* dispatchers, consistent with Fork 5 — not
  counted here.) **This is the format the spine becomes — we promote it, not replace
  it.**
- **The mutation surface is wide, and Rust has two effect *interpreters*** (the
  consolidation problem): `renderer.rs` operates the YAML effect vocabulary on
  `AppState`, `effects.rs` on `StateStore`/`Model`. But beyond those, **~148
  `set_document` call sites span 13 files** (also `menu_bar`, `keyboard`, `clipboard`,
  the type tools, `yaml_tool`, and inside `controller.rs`); `snapshot()` itself is
  issued from many native sites (e.g. ~16 direct `tab.model.snapshot()` calls in
  `renderer.rs`), while `actions.yaml` declares only a couple of `doc.snapshot`
  effects. So "one mutation path" (Fork 3 / increment 1) means funneling all of these
  through one enforced chokepoint — substantially more than merging the two
  interpreters.
- **Dialog Preview is an out-of-band channel.** `preview_doc_snapshot` (capture / restore
  / clear) deliberately bypasses undo — the precedent for "mutations excluded from the
  journal," and the template for the AI propose-then-commit gate (§8).

---

## 4. The design

Keep the whole-Document snapshot stacks **exactly as they are** as the O(1) undo/redo
mechanism. Layer a typed **Transaction journal** on top as the legible / replayable /
mergeable artifact. Keep the two honest with a **mandatory gate**: for every fixture,
replaying the journal from the checkpoint must serialize byte-identical to the
snapshot-path document.

- Not **event-sourcing** (journal-as-truth): that pays the full tax (the log is
  untrustworthy until every path brackets) and keeps two reversibility models
  convergent, for coverage the gate already buys.
- Not a **passive sidecar** (snapshot-as-truth, journal advisory): an incomplete op
  would pass every undo fixture undetected. The gate makes faithfulness a
  compile/test-time guarantee, which is the antidote to this project's signature
  "dead-but-green CI" failure mode (`VISION.md` §4).

The op vocabulary does **double duty**: it is the edit surface for every mutation
**and** (for `LIVE_ELEMENTS.md`'s recorded provenance) a generator language — though a
recorded generator draws only from a **replay-safe subset** of it (side-effect-free,
input-addressed, no op that mutates another Live element's generator;
`LIVE_ELEMENTS.md` §4 / fork L5), not the full vocabulary. Build it once here; reuse
the subset there. Promoting `apply_op` from `#[cfg(test)]` into a runtime `op_apply`
module makes live-edit, replay, and the future AI **one code path**.

---

## 5. The record shape

Plain JSON (same portability discipline that made `common.id` portable), canonicalized
with the `document_to_test_json` sorted-key / fixed-float rules so the journal file is
itself byte-pinnable.

**Primitive op** — a superset of today's fixture op (existing keys unchanged, so the
existing operations fixtures keep replaying):

```
{
  "op": "<verb>",            // the existing apply_op verb inventory, verbatim
  ...flat params...,         // literal payload as fixtures use today (dx/dy, path:[..],
                             //   transform:{a..f}, id, char_start/char_end/...)
  "targets": ["<common.id>", ...]   // Fork 4: resolved ids of elements read/written,
                             //   captured from v1 (recipe-safe + merge conflict detection)
}
```

**Transaction** — the atomic / reversible / summarizable unit (`VISION.md` §10 item 2);
*replaces* snapshot-boundary grouping. `snapshot`/`undo`/`redo` are **reclassified as
history navigation** and removed from the op vocabulary.

```
{
  "txn": "<8-char base36 id>",   // minted via the seeded-rng seam at the chokepoint,
                                 //   NEVER inside a Controller (§7)
  "name": "<actions.yaml verb>", // artist/AI-legible op name → the semantic-summary surface
  "ops": [ PrimitiveOp, ... ],   // ordered; boolean_union = {name, ops:[boolean_op, simplify]}
  "summary": "<human text>",     // optional; else derived from name + targets + actions.yaml
  "actor": "artist|ai|peer:<id>",// reserved now (cheap; expensive to retrofit)
  "parent": "<txn|null>",        // causal edge → widens to a parent-set for a merge DAG
  "lamport": <int>,              // logical clock → widens to a {actor:int} vector clock
  "label": null | "<version>"    // non-null = a labeled point in the stream (versioning)
}
```

**The journal cursor.** The journal is `op_journal: Vec<Transaction>` plus a
`journal_head` index — a **cursor**, not a high-water mark: `commit_txn` truncates the
journal at `journal_head` and appends (so a new edit after undo drops the redo tail),
`undo` decrements it, `redo` increments it. `saved_journal_head` is captured at save, and is
none once a new edit has cut off the step it points at (2026-12-30: the same count of steps
is then another document), or when a drawing comes back from the last session unsaved.
The unified `is_modified` is `journal_head != saved_journal_head` — which makes
"undo back to the saved point ⇒ not modified" true (see §9 for the per-app churn this
implies) — or an open transaction that has written: a typing session commits when it ends
or another command runs, and a document closed before that must still ask (2026-12-18). A nudge
does not fold into a saved step (§9, "coalescing"), for the same reason. Saving and undoing commit an
open transaction first. The journal, `journal_head`, and `saved_journal_head` are **per-document**
(per tab), like the undo stacks today; cross-document merge therefore needs a document
identifier, which `targets:[common.id]` does not yet carry (deferred with collaboration).

**Session fixture** — strict superset of today's `{name, setup_svg, ops, expected_json}`;
the capture/replay + version artifact:

```
{ "name":..., "setup_svg":..., "txns":[ Transaction, ... ], "expected_json":"golden.json" }
```

A bare legacy `"ops":[...]` reads as one implicit anonymous transaction during
migration — **except** where the ops embed `snapshot`/`undo`/`redo`, which must be
explicitly reshaped (§9), not auto-wrapped. **Scope:** a fixture is **single-document**
in v1; a real interactive *session* also spans tabs, clipboard, tool state, and layout —
capturing that multi-document envelope is deferred (only the document journal is in v1).

There is **no `transient` field**: preview / out-of-band mutations bypass `begin_txn`
entirely and produce no Transaction — that bypass *is* the enforced out-of-band channel
(§8). An empty transaction (zero ops, or one whose net document change is byte-identical)
is **not journaled** — see the `commit_txn` no-op rule in §9.

---

## 6. The mandatory gate (`checkpoint_equivalence`)

The load-bearing honesty mechanism. In **every** operations fixture, from the increment
that introduces the journal: replay the journal from `setup_svg`, serialize, and assert
**byte-identical** to the snapshot-path `document_to_test_json`. It must never be
skippable — if it is ever made optional, the co-equal design's guarantee evaporates and
we are back to "dead-but-green."

This is the same *spirit* as the reference graph's `index == rebuild` and
`cached == fresh` debug-asserts — a per-run proof carried by the whole suite rather than
spot-checked — though stronger: those check a one-directional derived cache against its
source, whereas this reconciles two **co-equal** representations (snapshot and journal).

---

## 7. Determinism & id rules

Replay must be a pure, deterministic function of inputs (`VISION.md` §8):

- **`txn_id` minting** happens at the chokepoint, **never inside a Controller**
  (Controllers take ids as params — the rule already exists because the codebase was
  bitten by entropy-during-replay). Cross-language byte-pinning is the subtlety:
  `REFERENCE_GRAPH.md` §4 locks element-id rng minting as *per-app, not shared-fixture*,
  so a journal carrying live-minted `txn_id`s would **not** byte-compare across apps.
  Fixtures must therefore mint `txn_id` from a **deterministic counter under replay**
  (e.g. `txn-0`, `txn-1`, … — exactly how `element_ids.json` pins element ids as
  `rect-0`/`group-0`, not random base36), so the journal file is byte-shareable; live
  runs draw entropy. (Open: counter vs excluding `txn_id` from the byte compare — §12.)
- **Recorded-recipe output ids are *derived*, not minted** (from `LIVE_ELEMENTS.md`):
  because minting is per-app non-deterministic, a recorded generator derives its output
  ids deterministically from `(the live element's own id + position-in-trace counter)`,
  so replay keeps stable output identity and downstream liveness survives.
- **Ordering**: sorted-id order for any *set-valued* recompute (the §8 trap — never
  hashmap order); a transaction's `ops` are intrinsically ordered and replayed verbatim.
- **No hidden state, but do NOT normalize selection away.** Selection-relative ops
  (`select_rect` then `move_selection`) keep their inputs reproducible, but selection is
  itself serialized `Document` state (and `undo_redo_laws.json` exercises the
  select+move pair), so dropping the `select_rect` op and rewriting to `move([ids])`
  would make the replayed document's selection differ from the snapshot path and **fail
  the byte-gate**. So the transaction keeps the selection op verbatim; `targets:[id]`
  (Fork 4) is additive metadata recorded *alongside*, for recipe-rebind and merge
  conflict-detection — never an op rewrite.

**Invariant-enforcement strictness differs by app, intentionally.** The
id-index-rebuild and `in_txn` mutation-path gates use OCaml `assert` (active in
release) but Rust `debug_assert!` (stripped in release). So on an invariant
*violation* — which must never happen in correct operation — OCaml aborts
where Rust proceeds. This is a deliberate fail-fast choice, not a
divergence in normal behavior; both fire identically in debug/test, and the
conformance corpus never exercises a violation. (Arc 1 S1c, ratified
2026-07-22: in the Rust and Swift release builds the `in_txn` gate no longer
proceeds *silently* — a stray un-bracketed `set_document` logs loudly and
self-brackets, keeping the journal complete; see §8.4.) If strict release
crash-parity is ever required, add `-noassert` to the OCaml release build or
promote the Rust `in_txn` `debug_assert!` ONLY — NEVER the O(document)
id-index-rebuild `debug_assert!`s, which sit on the per-mousemove hot path
and would make every release drag frame O(document).

---

## 8. Keep-ready — design in now, build later

Cheap now, expensive to retrofit across five apps + the fixture corpus, so they ship in
the **first** pinned format even though collaboration/versioning land much later:

1. **Causal metadata on every Transaction** — `txn_id`, `parent` (single edge now →
   parent-set later), `lamport` (scalar now → vector clock later), `actor`. ~4 fields.
2. **`targets:[common.id]` on every primitive op** (Fork 4) — gives merge conflict
   *detection* and semantic summaries now; the path→id-*primary* flip is deferred but the
   field that enables it ships now.
3. **`label` on Transaction** — non-null marks a version point (`VISION.md` §6.9); free
   later.
4. **The out-of-band channel + the AI accept path** — the preview-snapshot bypass is the
   *one* sanctioned non-journaled path and the template for the AI propose-then-commit
   gate. Concretely: the AI proposes into the preview snapshot (no Transaction); on
   **accept**, the proposed edits are replayed through `begin_txn`/`commit_txn` into a
   single Transaction with `actor: "ai"` (legible + summarizable like any other); on
   **reject**, `restore_preview_snapshot` discards them. The deferred "make
   `set_document` assert 'inside an open transaction OR the preview flag'" item is
   **DISCHARGED (Arc 1 S1, 2026-07-23)** by the shipped three-method split plus the S1
   hardening: `set_document` live-asserts `in_txn` (debug/CI); `edit_document`
   self-brackets; and the sanctioned non-undoable channel is
   `set_document_unbracketed(doc, intent)`, where every call site states a typed
   `NonUndoableIntent` (Selection / PreviewReapply / LiveDrag / TestOnly —
   census-frozen; Selection and TestOnly carry debug-only teeth). All non-history-nav
   writes funnel through the single `write_document` (undo/redo carry their paired
   index O(1) by design), and release behavior is the ratified S1c fail-safe: debug/CI
   hard assert (the referee); release logs loudly + self-brackets, so the journal
   stays complete and the app survives. Both active ports mirror all three semantics.
5. **Retention/compaction decoupled from `MAX_UNDO`** — the undo *checkpoint* stack stays
   capped at 100, but journal retention (for versioning) is a separate policy; design the
   truncation (drop old ops, keep a coalesced baseline) identically in all apps from the
   start, or replay-from-origin diverges where the gate isn't looking.
6. **Persistence** — undo stacks are **not** persisted to disk today (session-only).
   Keep the journal **session-only in increments 1–3**; journal-to-disk arrives with
   versioning, so the on-disk format is settled deliberately, not by accident now.

---

## 9. The increment plan

Each increment is independently CI-green; write tests first (CLAUDE.md).

- **Increment 1 — mutation-path consolidation (Rust; zero behavior change; no journal
  yet).** Bigger than "merge two runners": make `set_document` (+ `snapshot`) the single
  **enforced** chokepoint and route **all ~148 `set_document` sites across 13 files**
  through it — the two effect interpreters (`renderer.rs`/`effects.rs`) plus the native
  callers (`menu_bar`, `keyboard`, `clipboard`, the type tools, `yaml_tool`, and the
  in-`controller.rs` `snapshot` at the boolean+simplify site). Verify the other three
  native apps are already single-path. Pinned by the existing suite + the 32 operations
  fixtures. **Trap:** when `snapshot` moves under the chokepoint, relocate
  `redo_stack.clear()` with it — today `set_document` does *not* clear redo, only
  `snapshot()` does, so missing this silently breaks "redo clears on a new edit."
  (This increment is the larger half of the work; it is the price of the consolidate-
  first decision and is what makes the journal complete-by-construction in increment 2.)
- **Increment 2 — journal + transactions + gate, through the one chokepoint.** Promote
  `apply_op` → runtime `op_apply`; add `op_journal: Vec<Transaction>` + `journal_head`;
  `begin_txn`/`commit_txn` wrapping `snapshot`; every op records `targets` (Fork 4) +
  reserve the merge metadata (§8); convert boolean+simplify to one transaction and
  **delete `take_snapshot`**; reshape the undo-law fixtures across all four harnesses
  (Fork 2); wire the mandatory `checkpoint_equivalence` gate (§6). Because of increment
  1, the journal is complete from the moment it exists.
  - **Trap:** `boolean_union`/`simplify` are **not** in `apply_op` today (only in
    `actions.yaml`) — they must be added to `op_apply` before boolean can be journaled.
    Unifying the ~20-verb `apply_op` with the ~230-action `actions.yaml` is a real
    ongoing project, not a free byproduct of "same vocabulary."
  - **`is_modified` unifies** to `journal_head != saved_journal_head`, under which "undo
    back to the saved point ⇒ not modified." This is an **observable** change, and the
    churn is the *opposite* of first intuition: today **Swift** alone uses value-equality
    (`document != savedDocument`), which already matches the cursor semantics; **Rust,
    OCaml, Python, and Flask** all use generation/identity (and `set_document` bumps the
    generation even on undo), so they report *modified* after undo-to-saved and **all
    four must flip** to the cursor. So it is a 4-way change (the four generation/identity
    apps), with Swift the one that already conforms.
- **Increment 3+ — the dependents.** Capture/replay sessions → versioning labels →
  **recorded live elements** (`LIVE_ELEMENTS.md`) → the deferred id-primary flip +
  collaboration → fold the layout-op vocabulary under one `Op` trait.

### Increment 3b-B — production op-capture (scope decided 2026-06-18)

3b-A (the `Recorded` mechanism + `capture_recipe` + `evaluate_with`) is merged to
main across all four native apps. 3b-B closes the last gap: today PRODUCTION
transactions are **opaque** (`name=None, ops=[]`) — only the `#[cfg(test)]`
`apply_op` path records ops — so a recipe can't be captured from a real
demonstration. 3b-B makes production edits journal real ops + a name.

**Decision (Pragmatic Hybrid):** promote `apply_op` out of `#[cfg(test)]` into a
shared runtime `op_apply` module (the §4 single-path end-state, in the increment
that needs it; harden its param `unwrap`s so production can't panic), then adopt
it from the production effect path for **exactly the three replay-safe verbs**
`capture_recipe` consumes — and name every gesture.

**v1 IN SCOPE (Rust first, then Swift → OCaml → Python):**
- `select_rect` (from `doc.select_in_rect`) — records `targets:[common.id]` of the
  resolved selection (the keystone: `capture_recipe` seeds its working set from
  `op.targets`, so empty targets ⇒ empty recipe — **`targets` is load-bearing
  here, not deferrable metadata**). Param-shape note: translate the YAML marquee's
  `x1/y1/x2/y2/additive` into the harness `x/y/width/height/extend` so replay is
  byte-identical. While a group is isolated (G11) the op also carries `root`, the
  innermost isolation entry, and selects among that container's children; the key
  is written ONLY while isolated, so every op recorded outside isolation is
  unchanged.
- `copy_selection` (from `doc.copy_selection`) — `targets` = **pre-mutation** source
  ids.
- `move_selection` (from `doc.translate_selection`) — `targets` = pre-mutation moved
  ids.
- **`name_txn` at the action layer** — every production transaction gets its
  `actions.yaml` verb name (fixes the `name=None` legibility hole for *all* actions,
  not just the three), via one `name_txn` call when `owns_txn`.
- Reuse the locked `checkpoint_equivalence` gate verbatim + a **scoped, per-fixture**
  completeness assert (non-empty ops on the production path) — NOT a global
  `commit_txn` invariant (the other ~30 verbs legitimately still emit empty ops).
- The end-to-end payoff pin: production journal segment → `capture_recipe` →
  `RecordedElem` → edit source → `evaluate_with` → byte-pin the re-derived output
  (the eye demo on the real path).

**STATUS UPDATE (2026-06-19).** Most of what this section originally deferred has
since shipped + merged to main across the apps; the live tracking detail lives in
the `project_oplog_increment1` memory. Recap of what is now DONE (no longer
deferred): the **Layers/Artboard "Duplicate"** gestures journal real ops in Rust
(`duplicate_layer_selection` → `insert_after`; `doc.duplicate_artboard`) — both
route through the shared `op_apply` (the `renderer.rs::run_yaml_effect` AppState
runner uses the REAL `Model`, not a throwaway `StateStore` — the original note's
premise was wrong); the **full 33-verb `actions.yaml`↔`op_apply` unification** (26
journaling verbs, the rest correctly non-journaling) across all 4 native apps; the
**`set_document` mutation-path consolidation** (the enforced `in_txn` chokepoint) in
all 4 apps; **per-frame drag coalescing** (`commit_txn` merges adjacent same-gesture
move txns → one journal entry + one undo step) in all 4 apps (since 2026-12-18 the two
active ports hold a pointer gesture's transaction open to its release instead,
`workspace/tools/README.md`, "A pointer gesture is one transaction"; what is still merged
at the commit is a run of nudges of one selection, and selecting anything else ends the
run); the **3c-1 id-primary
op-addressing flip** (move/copy/select by id) in all 4 apps; and **3d** (the shared
`OpWorld` trait + a runtime `layout_apply` dispatcher) in all 4 apps; and
**sibling-app panel/menu production routing** — every panel/menu production handler
in Swift/OCaml/Python now routes through `op_apply` (was: only Rust did; the arms
existed in the siblings but their handlers mutated directly, so a real gesture
journaled nothing). Each sibling added per-verb-group production-route tests
(checkpoint_equivalence + one-step-undo) and kept the shared operations fixtures
byte-green; the `op_apply` dispatch arms are byte-unchanged (value-in-op element
carriage was added as additive non-arm fast paths). Two byproducts: Python's
`doc.wrap_in_group` (the `new_group` action) was a silent no-op for lack of a
registered handler and now works + journals (a parity *fix*); and the **native
no-orphan Delete/Cut** gesture, which only Rust's orphan-confirm path used to
journal, now journals a `delete_selection` op uniformly in **all 4 apps** (Rust
gained a `journal_delete_selection` helper over its 4 menu/keyboard sites).
Merged on `oplog-sibling-prod-routing`.

**Still genuinely deferred (demand-driven):**
- **3c-2/3/4** — op-inversion, document identity (`doc_id`), and the recorded-merge
  collaboration engine (merge model = recorded-merge-ready). Speculative until real
  multi-user demand; this section's §11/§12 cautions still apply.
- **3d-1's `OpWorld` trait** in the 3 sibling apps (low value — both harnesses
  already exist there).
- `common.id` is `Option`; `selection_to_ids` drops id-less elements, so a recorded
  source must carry a `common.id` — a documented prerequisite, not a bug.
- **Two verbs now MINT ids inside the effect, and they are NOT yet unified through
  `op_apply`** (they are in the deferred `doc.*` set this section covers):
  `doc.path.erase_at_rect` (a severing erase mints one fresh id per fragment) and
  `doc.blob_brush.commit_painting` (an N >= 2 merge mints one fresh id for the
  result). The mint is inside the effect because the count — indeed, whether a mint
  happens at all — falls out of the geometry, so the initiator cannot carry the ids
  in a payload the way `create_artboard` / `make_instance` do.
  **WHEN THESE TWO VERBS ARE UNIFIED THROUGH `op_apply`, THE MINTED IDS MUST BE
  CARRIED IN THE OP PAYLOAD** (value-in-op, exactly as `create_artboard` journals its
  minted id as a literal), or replay will mint DIFFERENT ids and
  `checkpoint_equivalence` will diverge. Undo is unaffected either way — it restores
  by snapshot, not by replay. Cross-port determinism today comes from seeding both
  ports' id source identically (`set_test_id_rng` / `setTestIdRng`), which is how the
  creation verbs are already gated.
- Control-point granularity for recorded recipes. Flask stays forward-replay-only
  (no live canvas).

---

## 10. Cross-language equivalence plan

Reuse the existing harness wholesale; add nothing structural. The journal file **is** a
cross-language fixture, compared via `document_to_test_json` byte-equality, loaded by the
four `apply_op` dispatchers. Pins, write-tests-first, in order:

1. **Reshape the undo-law fixtures** (`undo_redo_laws.json`, `undo_move`,
   `undo_redo_equals_op`, `double_undo_equals_op1`) into transaction-boundary form, in
   all four native harnesses **together** (the op-vocabulary change is simultaneous). Add
   new laws: `journal_head` tracks the undo cursor; redo clears after a new committed
   transaction; an empty/no-net-change transaction is not journaled (the `commit_txn`
   no-op rule — note there is no `abort_txn` today and `snapshot` has no rollback, so
   either define `abort_txn` or specify "commit elides a zero-effect transaction").
2. **The `checkpoint_equivalence` gate** (§6) in every operations fixture.
3. **`boolean_union_simplify_grouping`** — one undo entry == one transaction with two
   child ops == today's exact `expected_json`.
4. **`txn_metadata`** — `txn_id`/`lamport`/`parent`/`actor` serialize byte-identically
   when `txn_id` is a deterministic counter under replay (the way `element_ids.json` pins
   element ids as fixed counters `rect-0`/`group-0` — a codec golden — **not** random
   base36; live minting is per-app per `REFERENCE_GRAPH.md` §4).
5. **`is_modified` unification** — canonical = `journal_head != saved_journal_head`;
   re-pin the **four** generation/identity apps that change (Rust, OCaml, Python, Flask);
   Swift already conforms (§9).
6. **Flask** = forward-replay + serialization round-trip only (its JS engine has a Model
   with undo/generation but no native interactive editor driving transactions, and its
   `doc.snapshot` effect is a placeholder no-op); its generation-based `is_modified`
   joins the four that flip to the cursor target.

---

## 11. Risks

- **"All fixtures pass unchanged" is false** for the undo-law fixtures: they embed
  `snapshot`/`undo`/`redo` as flat ops we are removing. Budget the reshape as explicit
  work, all four harnesses together — do not let the "additive" framing hide it.
- **The redo-clear relocation** (§9 increment 1) silently breaks a reversibility law if
  missed. Add a fixture for it.
- **`boolean_union`/`simplify` aren't in `apply_op` yet** — the "same vocabulary" claim
  hides the `apply_op`↔`actions.yaml` unification work.
- **Two sources of truth can silently diverge** — the mandatory gate is the *only* guard
  and adds memory + a retention story that must be identical across apps. If the gate is
  ever optional, the design's guarantee is gone.
- **Merge-readiness here is metadata + conflict-detection, not reorderable streams.**
  Path-keyed and selection-relative ops are non-commutative; increments 1–3 produce a
  *recorded*-merge-ready stream (versioning + AI legibility are real), **not** a
  *mergeable* one. State this loudly so no one expects collaboration before the deferred
  id-primary / op-inversion work.
- **`is_modified` unification is an observable behavior change** in **four** apps (Rust,
  OCaml, Python, Flask — all flip to the journal-head cursor; Swift already conforms) —
  re-pin or equivalence silently breaks.
- **Consolidation is the larger half.** Increment 1 routes ~148 `set_document` sites
  across 13 files through one enforced chokepoint (not "merge two runners"); this is the
  price of the consolidate-first decision and lands before any op-log payoff.

---

## 12. Open questions

- **Recorded-element `release` semantics** (carried from `LIVE_ELEMENTS.md`): what
  `release` means for a transaction-defined element is undefined. (Note: that
  `expand`/`release` *operations themselves* are journaled is **not** an open question —
  it is a Fork-3 consequence: `expand_compound_shape`/`release_compound_shape` mutate the
  document and so flow through the chokepoint into transactions like any other op.)
- **`txn_id` cross-language pinning** — deterministic counter under replay (§10 item 4)
  vs. excluding `txn_id` from the byte compare. Leaning counter, to keep the journal file
  fully byte-shareable.
- **Undo of a transaction with side effects on shared inputs** — the snapshot mechanism
  handles it (whole-document restore), but the *journal*'s inverse story for collaboration
  is the deferred op-inversion project.
- **Granularity of `targets`** — do read-only reads count as targets (for conflict
  detection) or only writes? Leaning writes + explicit reads where a recipe depends on
  them.
- **Layout-op unification** (Fork 5) — the shared `Op` trait spanning document ops and
  `apply_workspace_op` is committed-in-principle but unscheduled; keep it tracked so a
  third vocabulary does not entrench.

---

## 13. Wave-1 addenda (Arc 1, 2026-07-22)

**Op-error channel (S3).** `op_apply` / `opApply` return a typed
rejection — Rust `Result<(), OpError>`, Swift `@discardableResult
OpApplyError?` (Optional, deliberately NOT `throws`) — with six frozen
classes: `MalformedEnvelope`, `UnknownVerb`, `MissingParam`,
`BadParamType`, `MissingTarget`, and `LockedTarget` for a paste that a
locked active layer refuses (LAYER_STRUCTURE.md §17.3). The channel is a SIGNAL, not a behavior
change: every Err path mutates nothing and journals nothing,
byte-identical to the prior silent skip; begin_txn-before-arm,
skip-before-record_op, and commit_txn's no-net-change drop are preserved
exactly. Invariant: an op Errs exactly when the dispatcher rejects it for
a FAULT before `record_op`; benign no-ops (empty-selection delete,
identity transforms, move-up-at-top, empty wrap paths, ineffective attr
writes) and by-design defaults (missing numerics→0.0, missing index→0 but for
`move_elements`,
missing name→"", dangling reference ids, field-level type-mismatch skips
inside `create_artboard.fields`) stay Ok. Negative fixtures carry per-op
`expected_error` fields (the bare class name) inside the offending op
objects; the runners assert the class on annotated ops and success on all
others, and journal replay asserts every replayed op succeeds — journals
only ever contain succeeded ops, so the `checkpoint_equivalence` gate is
correspondingly stronger. Out of scope by design: `layout_apply` and the
`RecordedElem` recipe replayer deliberately keep the swallow doctrine —
non-journaled surfaces with different economics (layout ops never enter
the journal; a recipe replays inside a live-element cache rebuild where a
mid-recipe abort would corrupt the cached output), so a rejected op there
remains a silent skip.

**`move_elements` wants its index.** It must be given its index. Missing, it
is refused with MissingParam; a value that is not a whole number of 0 or more
(true, 0.5, -1, "0", and also 1.0) with BadParamType; a number beyond the end
of the parent with MissingTarget. A refused move changes nothing. The default
"missing index is 0" does not hold for it.

**`MissingTarget`.** `MissingTarget` is the answer when the path of an
operation is empty or names no element: for `select_path`, `select_element`,
`add_to_selection`, `delete_at`, `unpack_group_at`, `set_element_name`,
`set_element_visibility`, `cycle_element_visibility` and
`toggle_element_lock`. `unpack_group_at` gives it also for an element that is
no group, a layer or a `<use>` too; an empty group is a group and goes.
`set_target_layer` gives it when the path is empty or its first number names
no layer. `move_elements` gives it when any one of its `paths` is unfit in
this way, when the `parent` names nothing, or when the index is past the end
of the parent, and then moves nothing. The empty `parent` is NOT unfit: it is
the drawing itself, where a layer may go. `wrap_in_group` and `wrap_in_layer`
give it only when none of the paths names an element, while an empty list is
no error. A move that the rules of the Layers panel forbid, such as into a
plain shape, into itself, or of a shape out of all
layers, does nothing and is no error. `assign_id`, `detach`, `make_symbol`,
`redefine`, `create_reference`, `set_instance_transform` and
`set_character_attribute` do nothing with such a path and give no error.

The verbs that name an artboard give `MissingTarget` too when no artboard has
the id: `duplicate_artboard`, `delete_artboard_by_id` and
`set_artboard_field`. `move_artboards_up` and `move_artboards_down` pass over
an id that is not there and give no error. An `id` that is left out is
`MissingParam`.

**Appendix — the reachable-intent map (S6).** The
`actions.yaml`↔`op_apply` unification described above ("26 journaling
verbs") now has a machine referent: `scripts/gen_intent_map.py` generates
`intent_map.json` + `INTENT_MAP.md` from `workspace/workspace.json` — the
authoritative enumeration the "Phase P1–P7" code comments previously
lacked. It classifies all 236 actions at the `dispatch_action` seam (24
journaling; verb table: 26 always-journaling + 3 journal-param-gated
`doc.{scale,rotate,shear}.apply` classified per call site + 11 never),
CI-gated for freshness by `scripts/check_intent_map.sh` in the
workspace-json-fresh job. Readers wanting the list should open
`INTENT_MAP.md`, not grep this file. Scope caveat, stated in the map
itself: the action seam only — 45 `doc.*` effect verbs, including every
drawing verb, are reachable solely from tool/panel/dialog YAML and are
outside the map. (Count note: the prose "33-verb unification" above
reflects its writing date; the seam now carries 36 `doc.*` verbs — growth
since, not a discrepancy. The 26 journaling-verb count matches exactly.)

---

## 14. Host-key transactions journal with `ops: []` (2026-11-18)

**Measured on the engine, not reasoned.** A panel that edits the document through
a *key* has no `doc.*` verb in its path. A slider's `gradient_stops`, the Gradient
menu's Reverse Gradient, and the stroke, properties, character, paragraph and
opacity fields are all such keys. Six hosts apply them (`panel_behavior.rs`:
gradient, stroke, properties, character, paragraph, opacity), each in its own
transaction, and none goes through `op_apply`.

- **Undo is unaffected.** Reverse Gradient on a selected rect, then `undo`,
  restores the document byte-for-byte. Undo is the snapshot stacks of §3, which
  never read ops.
- **The journal sees the transaction, not the edit.** Reverse Gradient records
  `Transaction { name: "gradient_reverse", ops: [] }`. The `doc.*` control
  (`lock`) records `ops: [lock_selection]`.
- **The readers of `ops` today, and how each treats `[]`,** are listed in
  `scripts/check_ops_readers.py`, which fails on any reader it does not name.
  - Coalescing (both ports) declines unless there is exactly one op, so a
    host-key edit never merges. Inside a gesture a move is added to the move
    before it (`record_op`), which reads no list that could be empty.
  - The recorder replays ops into a fixture and flags an empty transaction as
    `opaque_transaction_without_ops`, so a recorded host-key edit replays to
    nothing, loudly.
- **Ripens-when (ruled 2026-11-18):** typed ops per host through `op_apply`
  become REQUIRED the day a reader is added for which an empty list is a wrong
  answer: op replay, the `checkpoint_equivalence` gate of §6, or the intent
  ledger. The gate stops that reader's author; the same sentence sits in
  `op_log.rs`'s header.

**Swift, measured 2026-11-18 (STATUS-jas row 155):** ops are `[]` as on the
engine. But the transaction was ANONYMOUS (`name: nil`), because Swift's panel
route (`runYamlActionByName`) ran its effects outside the journal
owner-bracket, and `Model.editDocument` opened and closed its own
transaction. Fixed in the same change: the route passes `model` and
`actionName`, and a transaction `editDocument` opens inside an action's batch
takes the action's name (`Model.batchActionName`). Both ports now journal
`{name: gradient_reverse, ops: []}` (pinned by
`gradientMenuReverseJournalsANamedTransaction`). Undo restores on both.
REASONED, NOT MEASURED: the engine opens one transaction per batch
(`panel_behavior.rs`, `begin_txn` when none is open), while Swift opens one per
`editDocument`. A batch writing two host keys would then be one undo step on
the engine and two on the Mac. Which actions write two is not censused.
