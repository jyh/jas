//! Observable model that holds the current document.
//!
// Public API surface; can_undo / can_redo / is_modified are wired by
// the editor shell, which isn't fully integrated yet.
#![allow(dead_code)]
//!
//! In the Dioxus version, reactivity is handled by Dioxus signals rather than
//! manual callbacks. The Model still owns undo/redo stacks and filename state.

use super::document::{outermost, Document, ElementPath};
// Phase 4b: the persistent id->element index + its builders live in the CORE
// `document::id_index` module (not the web-gated `canvas::render`), so the
// Model — which is core — compiles under `--no-default-features` and the
// web-decoupled cross-language harness driver builds again.
use crate::document::id_index::{incremental_update_index, rebuild_id_index, IdIndex};
// OP_LOG.md Increment 2: the typed Transaction journal layered on the snapshot
// stacks. `document_to_test_json` (core, not test-gated) gives the canonical
// "net document change is byte-identical" comparison for the commit no-op rule.
use crate::document::op_log::{PrimitiveOp, Transaction};
use crate::geometry::element::{Color, Fill, Stroke};
use crate::geometry::test_json::document_to_test_json;

const MAX_UNDO: usize = 100;

static NEXT_UNTITLED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);

fn fresh_filename() -> String {
    let n = NEXT_UNTITLED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("Untitled-{n}")
}

/// Highest `N` among `Untitled-N` names in `existing` (0 if none). Pure —
/// the unit-testable core of [`advance_next_untitled_past`].
fn max_untitled_n(existing: &[String]) -> usize {
    existing
        .iter()
        .filter_map(|f| f.strip_prefix("Untitled-").and_then(|s| s.parse::<usize>().ok()))
        .max()
        .unwrap_or(0)
}

/// Bump the `Untitled-N` counter past any names already in use (e.g. from
/// session restore) so the next [`fresh_filename`] cannot collide. Without
/// this, restoring a session that contains `Untitled-1` and then doing
/// File > New produces a second `Untitled-1` tab. Mirrors OCaml
/// `Model.advance_next_untitled_past` and the Python equivalent. Only ever
/// moves the counter forward.
pub(crate) fn advance_next_untitled_past(existing: &[String]) {
    NEXT_UNTITLED.fetch_max(
        max_untitled_n(existing) + 1,
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// Why a write is deliberately NOT undoable — the required classification of
/// every [`Model::set_document_unbracketed`] call (Arc 1 S1, census-frozen
/// 2026-07-23). Mirrored by Swift `NonUndoableIntent` in `Model.swift`.
///
/// Census summary (production sites at freeze; both active ports):
/// - `Selection` — 10 Rust / 9 Swift sites: selection-only writes. The
///   `Controller` select family (`select_all`, `set_selection`,
///   `add_to_selection`, `toggle_selection`, `select_element`,
///   `select_control_point`, `select_flat`, `select_recursive`), canvas
///   click-select in `renderer.rs`, and (Swift) layers-panel row select +
///   tool-change selection restore.
/// - `PreviewReapply` — 3 Rust / 3 Swift sites: the dialog-preview transform
///   applies (`scale_apply` / `rotate_apply` / `shear_apply` in
///   `effects.rs`), written out-of-band off the preview snapshot; only the
///   CONFIRM path journals (OP_LOG.md §8.4).
/// - `LiveDrag` — 3 Rust / 3 Swift sites: per-tick writes inside a drag —
///   the artboard tool's live frames (`artboard_drag_write`, each on the
///   document restored from before the drag) and
///   the per-tick color apply during a picker drag
///   (`map_selection_fill_live` / `map_selection_stroke_live`). The colour
///   ticks take no checkpoint at their start, so their first tick keeps the
///   pre-drag document (`begin_live_gesture`) and the release's commit
///   checkpoints THAT; an artboard drag's commit restores that document first,
///   so its own checkpoint is it. Either way the whole drag is one undo step
///   back to before it.
/// - `TestOnly` — test-fixture seeding (46 Rust / 64 Swift test-file sites at
///   freeze, routed via the `#[cfg(test)]` [`Model::set_document_for_test`]
///   helper); production code can never pass it (debug-asserted).
///
/// NOT variants, per the census: `ViewState` (zero production view-state
/// writes go through this channel in either port — view state lives outside
/// the `Document`), and `HistoryNav` (undo/redo write via their own
/// paired-index path here and via the `didSet` chokepoint in Swift; neither
/// port routes history navigation through this channel).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NonUndoableIntent {
    /// The new document differs from the old ONLY in selection state
    /// (debug-validated in [`Model::set_document_unbracketed`]).
    Selection,
    /// Dialog-preview re-apply off the captured preview snapshot; the
    /// CONFIRM path journals separately.
    PreviewReapply,
    /// Per-tick write inside a drag gesture; undo is captured once at the
    /// gesture boundary.
    LiveDrag,
    /// The active layer moved -- the document differs ONLY in
    /// `selected_layer`.
    ///
    /// Clicking a row in the Layers panel makes that layer active so the next
    /// drawn shape lands in it. That is a CURSOR move, not artwork, and it must
    /// not cost an undo step.
    ///
    /// A separate variant rather than widening `Selection`, whose validator
    /// deliberately pins `selected_layer` as a field that must NOT differ.
    /// Weakening a stated invariant to admit a new case is how invariants stop
    /// meaning anything; adding a case says what is actually happening.
    ///
    /// FOUND THE HARD WAY (2026-07-30): the Layers row click wrote this through
    /// plain `set_document` from 2026-05-01, when that was legal. The OP_LOG
    /// consolidation added the `in_txn` assert on 2026-06-19 without sweeping
    /// existing callers, so every Layers row click panicked a debug build --
    /// and being a `debug_assert`, release fell through to the self-bracketing
    /// path, which silently spent an undo step on a click instead. Neither
    /// behaviour was intended and no test could see either.
    ActiveLayer,
    /// Test-fixture seeding. Unreachable from production: debug-asserted
    /// against `cfg!(test)`.
    TestOnly,
}

/// The target that drawing tools operate on. The default is the
/// document's normal content; mask-editing mode switches the target
/// to a specific element's mask subtree so new shapes land inside
/// ``element.mask.subtree`` instead of the selected layer. Mirrors
/// the Swift / OCaml / Python ``EditingTarget`` counterparts.
/// OPACITY.md §Preview interactions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditingTarget {
    Content,
    Mask(Vec<usize>),
}

/// The transaction being accumulated between `begin_txn` and `commit_txn`
/// (OP_LOG.md Increment 2). `name`/`ops` are populated by the `op_apply` path
/// (sub-step 2.2); `gen_at_open` snapshots the generation at the owning
/// `begin_txn` so `commit_txn` can detect a zero-write transaction without
/// serializing.
#[derive(Debug, Clone)]
struct PendingTxn {
    name: Option<String>,
    /// The journal `actor` to commit under; `None` = the artist. Set only by
    /// [`Model::accept_proposal`] (docs/AGENT_API.md §2).
    actor: Option<String>,
    ops: Vec<crate::document::op_log::PrimitiveOp>,
    gen_at_open: u64,
    /// The gesture in flight holds it open to the gesture's end
    /// ([`Model::snapshot_txn`]).
    held: bool,
    /// How many of `ops` had run when `doc.preview.capture` took its document
    /// inside this transaction: a restore of that document undoes the rest.
    ops_at_preview: Option<usize>,
    /// Structural path remaps applied inside this transaction, stored on the
    /// undo checkpoint so undo/redo keep focus paths aligned.
    remaps: Vec<crate::document::op_apply::PathRemap>,
}

/// A pointer gesture in flight: from a press to its release, or to the tool
/// being left ([`Model::begin_gesture`]).
#[derive(Debug, Clone, Default)]
struct Gesture {
    /// One of its events is running ([`Model::gesture_event`]).
    in_event: bool,
    /// `doc.snapshot` has run in it, so its edits are one transaction.
    holds: bool,
    /// That transaction, set aside between two events.
    parked: Option<PendingTxn>,
    /// Undo came in the middle of it: the rest of it writes nothing.
    over: bool,
}

/// The text being typed in this document ([`Model::begin_typing`]).
#[derive(Debug)]
struct Typing {
    path: std::rc::Rc<std::cell::RefCell<ElementPath>>,
    /// The session's own flag: out when the text can no longer be typed in.
    open: std::rc::Rc<std::cell::Cell<bool>>,
}

/// Typing is over when its record goes, however it goes: the session ends, or
/// the document it was typed in is replaced, or another session takes its place.
impl Drop for Typing {
    fn drop(&mut self) {
        self.open.set(false);
    }
}

/// A copy of the Model (a dry run) is another document: what happens to its
/// text must not close the session of the one being typed in.
impl Clone for Typing {
    fn clone(&self) -> Self {
        Typing {
            path: std::rc::Rc::new(std::cell::RefCell::new(self.path.borrow().clone())),
            open: std::rc::Rc::new(std::cell::Cell::new(self.open.get())),
        }
    }
}

/// Continue `prev` by `new` when `new` only moves further what `prev` moved:
/// the offsets are summed into `prev` and `new` is spent. `prev` is either
///  * a copy, whose duplicate `new` then drags. The targets are not compared:
///    a copy records its SOURCE ids and the duplicate is born without one; or
///  * the same move verb on the same targets, with no parameter but `dx` and
///    `dy` differing.
/// False, and nothing changes, for any other pair.
fn continue_move(
    prev: &mut crate::document::op_log::PrimitiveOp,
    new: &crate::document::op_log::PrimitiveOp,
) -> bool {
    if !matches!(new.op.as_str(), "move_selection" | "move_by_ids") {
        return false;
    }
    let offset = |p: &serde_json::Value, k: &str| p.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
    let but_offset = |p: &serde_json::Value| {
        let mut p = p.clone();
        if let serde_json::Value::Object(m) = &mut p {
            m.remove("dx");
            m.remove("dy");
        }
        p
    };
    let copied = matches!(prev.op.as_str(), "copy_selection" | "copy_by_ids");
    let same_move = prev.op == new.op
        && prev.targets == new.targets
        && but_offset(&prev.params) == but_offset(&new.params);
    if !copied && !same_move {
        return false;
    }
    let sums = ["dx", "dy"].map(|k| (k, offset(&prev.params, k) + offset(&new.params, k)));
    if let serde_json::Value::Object(m) = &mut prev.params {
        for (k, sum) in sums {
            m.insert(k.into(), serde_json::json!(sum));
        }
    }
    true
}

/// A pending agent proposal (docs/AGENT_API.md §2).
#[derive(Debug, Clone)]
struct Proposal {
    id: String,
    actor: String,
    name: String,
    ops: Vec<serde_json::Value>,
    /// The document before the preview was applied.
    held: Document,
}

/// Why a proposal call was refused. Every refusal leaves the document and the
/// journal unchanged.
#[derive(Debug, Clone, PartialEq)]
pub enum ProposalRefusal {
    /// Another proposal (named) is already pending; one at a time.
    AnotherPending(String),
    /// A transaction is open; a proposal starts from a settled document.
    TransactionOpen,
    /// The named proposal is not pending: unknown, already accepted or
    /// rejected, or withdrawn by an artist edit or history navigation.
    NotPending(String),
    /// One of the proposal's ops failed to apply.
    OpFailed(String),
}

/// A named version point (OP_LOG.md Increment 3a / `VISION.md` §6.9). Stores the
/// document + paired index at a labeled journal cursor position so
/// `restore_version` is O(1) and sound regardless of whether the intervening
/// transactions carry replayable ops.
#[derive(Debug, Clone)]
pub struct Version {
    pub label: String,
    pub journal_head: usize,
    pub document: Document,
    pub id_index: IdIndex,
}

/// THE PASTE RUN — `workspace/actions.yaml` §paste, "Repeated pastes stack with
/// cumulative offsets". A pair: WHAT the run is counting, and HOW MANY offset
/// pastes of it have landed. The Nth consecutive paste of one payload lands at
/// `N * base_step` from the source.
///
/// `payload` is the RAW CLIPBOARD STRING — the text a port read off the system
/// clipboard, or the `svg` fragment markup the corpus supplies. Keying the run
/// to the payload rather than to a copy hook is what makes the reset rule hold
/// without the paste path knowing anything about the clipboard: a paste whose
/// payload differs starts a new run, so a copy of DIFFERENT artwork resets the
/// offset — INCLUDING AN EXTERNAL COPY from another application, which no in-app
/// hook could see. A copy of the SAME artwork does not reset, because the slot
/// at `+base_step` already holds the previous paste and landing a second copy
/// exactly on top of one is the single outcome the offset exists to prevent.
///
/// TWO CONSEQUENCES, both banked rather than ruled: markup differing only in
/// whitespace is a different payload and restarts the run; and the run is a
/// SINGLE SLOT, so copying B between two pastes of A loses A's count and the
/// next A lands back on the first. A fragment-keyed run would have the same
/// second limitation. Both are pinned by probes.
#[derive(Debug, Clone, PartialEq)]
pub struct PasteRun {
    /// The clipboard payload this run counts, exactly as the paste path
    /// received it.
    pub payload: String,
    /// How many OFFSET pastes of `payload` have landed. Never 0 once set: a run
    /// is created BY its first paste.
    pub count: u32,
}

/// One undo/redo checkpoint: the document, its paired id index, and the paste
/// run as it stood at that moment.
///
/// A NAMED STRUCT rather than the tuple this used to be, deliberately. Adding
/// `paste_run` to a `(Document, IdIndex)` tuple would have compiled at every
/// site that destructured two elements and silently dropped the third; naming
/// the fields makes the COMPILER enumerate every site in this file. Same
/// discipline as the Swift copy-site omission class (EDIT_SEMANTICS_FREEZE.md
/// §3.1), which has bitten this project five times — and it is not a Swift-only
/// hazard.
///
/// The paste run rides HERE, and nowhere else, because that is what makes
/// undo-then-paste equal redo: `begin_txn` captures the PRE-edit run, so undoing
/// a paste restores the count that paste incremented and the next paste lands
/// exactly where the undone one did. A run that outlived the artwork it counts
/// would leave a HOLE — a slot the artist can see is empty and cannot fill by
/// pasting — which is the same class of defect as a save-state table whose
/// lifetime does not match what it describes.
#[derive(Debug, Clone)]
struct Checkpoint {
    doc: Document,
    index: IdIndex,
    paste_run: Option<PasteRun>,
    remaps: Vec<crate::document::op_apply::PathRemap>,
}

/// True iff `new` differs from `old` in AT MOST the `selection` field — the
/// debug-only validation behind [`NonUndoableIntent::Selection`]. `Document`
/// has no derived `PartialEq`, so every non-selection field is compared
/// explicitly; `selected_layer` (the active-layer cursor) is deliberately
/// NOT aligned away — no production Selection site writes it, and a future
/// site that does should surface here for review. Only ever CALLED from a
/// `debug_assert!` (debug/CI builds); compiled unconditionally because
/// `debug_assert!` still type-checks its condition in release.
/// As [`differs_only_in_selection`], for the active-layer cursor: everything
/// must match EXCEPT `selected_layer`. Selection itself must also be equal --
/// a write that moves both is two changes and wants two intents, or a bracket.
fn differs_only_in_active_layer(old: &Document, new: &Document) -> bool {
    old.selection == new.selection
        && old.layers == new.layers
        && old.symbols == new.symbols
        && old.artboards == new.artboards
        && old.artboard_options == new.artboard_options
        && old.document_setup == new.document_setup
        && old.print_preferences == new.print_preferences
}

fn differs_only_in_selection(old: &Document, new: &Document) -> bool {
    old.layers == new.layers
        && old.symbols == new.symbols
        && old.selected_layer == new.selected_layer
        && old.artboards == new.artboards
        && old.artboard_options == new.artboard_options
        && old.document_setup == new.document_setup
        && old.print_preferences == new.print_preferences
}

/// The Align key object as [`Model`] watches it: its path, and whether a
/// document write has dropped it since the host last harvested it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyWatch {
    pub path: ElementPath,
    pub dropped: bool,
}

/// Holds an immutable Document with undo/redo support.
#[derive(Debug, Clone)]
pub struct Model {
    document: Document,
    /// Persistent id->element index paired with `document`
    /// (REFERENCE_GRAPH.md §2.4 Phase 4b). A pure function of `document`
    /// (always equal to `rebuild_id_index(&document)`; checked by a
    /// debug-assert gate), so it is never serialized and never part of
    /// Document equality. Stored here, alongside the snapshot, so paint reads
    /// it without rebuilding and undo carries it in O(1) (rpds structure
    /// sharing). The undo/redo stacks pair each Document with its index for
    /// the same reason.
    id_index: IdIndex,
    pub filename: String,
    undo_stack: Vec<Checkpoint>,
    redo_stack: Vec<Checkpoint>,
    /// THE PASTE RUN (`workspace/actions.yaml` §paste). `None` until the first
    /// paste of this session.
    ///
    /// It lives HERE — on the Model — and not in `Document`, and not in
    /// `AppState`. The Model is per-document in both active ports, so the run is
    /// per-document for free: pasting the same clipboard into a second open
    /// document starts at the base step there rather than continuing another
    /// document's run. It is never serialized by any codec, so it does not
    /// survive a save — a reopened file has no live clipboard relationship, and
    /// a paste offset remembered from a previous session would be a lie. And it
    /// is NOT a `Document` field because `Document` is a value type that many
    /// Swift sites rebuild field by field: a new field there is dropped silently
    /// at every one of them, which is exactly the copy-site omission class. The
    /// Model is a single owned value per tab with no copy sites at all.
    ///
    /// Undoability is bought EXPLICITLY instead, by carrying it on
    /// [`Checkpoint`] — the half of "document state" worth having, without the
    /// half (persistence) that would be wrong.
    paste_run: Option<PasteRun>,
    /// The Align panel's key object, watched across document writes (ALIGN.md
    /// §Panel state). In the engine the key lives in its store, where the host
    /// registers and harvests it with `align_host::harvest_key_object`; on the
    /// web this watch IS the key (`AppState::align_key`). Each of the four
    /// document writers that
    /// changes the selection marks it dropped when its path is no longer
    /// selected or the element at that path is not the one that was there
    /// (Group puts the new group at the key's path). Swift applies the same law
    /// at its document setter. Not undoable and not saved.
    key_watch: Option<KeyWatch>,
    /// The path the host last handed in for `key_watch`, kept across structural
    /// remaps so `harvest_key_object` recognizes a remapped watch as the same
    /// designation and delivers its new path back to the store.
    key_watch_seed: Option<ElementPath>,
    generation: u64,
    /// True while an undoable transaction is open (between `begin_txn` and
    /// `commit_txn`). OP_LOG.md Increment 1 consolidates every undoable mutation
    /// through this one bracket; `set_document` debug-asserts it so no undoable
    /// edit bypasses the bracket.
    in_txn: bool,
    /// The action whose effect batch is running, set by the batch's journal
    /// owner (`run_effects_into`, `run_yaml_effects_named_in_dialog`, OP_LOG.md §9)
    /// for its duration and read by [`Model::begin_txn`], so every bracket
    /// (`edit_document`, `with_txn`, or direct `begin_txn`) that opens a
    /// transaction inside the batch names it (row 415). `None` outside an action.
    pub batch_action_name: Option<String>,
    // --- OP_LOG.md Increment 2: the typed Transaction journal -------------
    /// The ordered Transaction journal, layered on top of the snapshot stacks
    /// (which remain the O(1) undo/redo mechanism — OP_LOG.md §4). The journal
    /// is the legible / replayable / mergeable artifact.
    op_journal: Vec<Transaction>,
    /// Cursor into `op_journal` — the count of transactions currently applied
    /// (0..=op_journal.len()). NOT a high-water mark: `commit_txn` truncates the
    /// journal here and appends (a new edit after undo drops the redo tail);
    /// `undo` decrements it, `redo` increments it. Kept in lock-step with the
    /// undo-stack depth (modulo the MAX_UNDO cap on the snapshot stack).
    journal_head: usize,
    /// The `journal_head` whose document the file holds, so that undo back to
    /// the saved point reads as not-modified (OP_LOG.md §5/§9). `None` when no
    /// state that undo or redo can reach is the file's: a new edit cut off the
    /// saved step, or the document was never saved as it is ([`Model::mark_unsaved`]).
    saved_journal_head: Option<usize>,
    /// See [`Model::edit_history`].
    session_history: Option<(bool, bool)>,
    /// The transaction being accumulated between `begin_txn` and `commit_txn`.
    /// `gen_at_open` lets `commit_txn` cheaply detect a zero-write (no-op)
    /// transaction without serializing.
    pending_txn: Option<PendingTxn>,
    /// The pointer gesture in flight, if any.
    gesture: Option<Gesture>,
    /// The text being typed, if any.
    typing: Option<Typing>,
    /// Another selection was made since the last commit, so the next move is
    /// not more of the same one (`actions.yaml` `nudge_selection`).
    selected_since_commit: bool,
    /// Deterministic txn-id counter: `txn-0`, `txn-1`, … (OP_LOG.md §7), the same
    /// discipline `element_ids.json` uses for element ids, so the journal file is
    /// byte-shareable across apps.
    next_txn_counter: u64,
    /// OP_LOG.md Increment 3a: named version points (`VISION.md` §6.9). Each
    /// labels a journal cursor position and stores the document + paired index
    /// at that point, so `restore_version` is O(1) and sound even though
    /// production transactions are opaque (no op replay needed). The label is
    /// also written onto the journal's transaction at that head (the `label`
    /// field reserved in Increment 2) so it serializes into the journal artifact.
    versions: Vec<Version>,
    /// Default fill for newly created elements.
    pub default_fill: Option<Fill>,
    /// Default stroke for newly created elements.
    pub default_stroke: Option<Stroke>,
    /// Per-document list of recently committed colors, newest first, max 10.
    /// Every entry is `#rrggbb`, lowercase (`runtime_contexts.yaml`): write it
    /// through [`Model::push_recent_color`], which normalises the form.
    pub recent_colors: Vec<String>,
    /// Mask-editing mode state. ``Content`` is the default; flipped
    /// to ``Mask(path)`` when the user clicks the Opacity panel's
    /// MASK_PREVIEW and the selection has a mask. Drives where
    /// [`Controller::add_element`] places new tool-drawn shapes.
    /// OPACITY.md §Preview interactions.
    pub editing_target: EditingTarget,
    /// Mask-isolation path. When ``Some(path)``, the canvas renders
    /// only the mask subtree of the element at ``path``. Entered by
    /// Alt/Option-clicking MASK_PREVIEW. OPACITY.md §Preview
    /// interactions.
    pub mask_isolation_path: Option<Vec<usize>>,
    /// The Layers-panel isolation stack, innermost last: each entry is the
    /// path of a container (a group, a layer, or a Transformed wrapper) the
    /// user entered. It belongs to the DOCUMENT, so each tab has its own
    /// (route 4 slice 3b, fork 1). Twin: JasSwift `Model.isolationStack`.
    pub isolation_stack: Vec<Vec<usize>>,
    /// Collapsed container paths in the Layers panel (`panel.collapsed_paths`).
    /// Held on `Model` beside `isolation_stack` so `apply_focus_remaps_and_watch`
    /// carries them through every structural edit, undo, and redo (row 891).
    pub layers_collapsed: std::collections::HashSet<Vec<usize>>,
    /// Element path currently being renamed inline in the Layers panel
    /// (`panel.renaming_element`), or `None` (row 891).
    pub layers_renaming: Option<Vec<usize>>,
    /// What the inline Layers-rename input holds since the user last typed
    /// (`oninput`), or `None` when nothing was typed; lives beside
    /// `layers_renaming` so a remap that closes rename mode clears any stale
    /// draft in the same seam (row 891).
    pub layers_rename_draft: Option<String>,
    /// The Layers panel's selected rows (`panel.layers_panel_selection`),
    /// independent of canvas selection (row 891).
    pub layers_panel_selection: Vec<Vec<usize>>,
    /// The canvas selection the Layers reveal last ran for (row 78). Carried
    /// alongside `layers_collapsed` so a structural shift of the same selected
    /// element does not reopen its collapsed ancestor (row 891).
    pub layers_reveal_seen: Option<Vec<Vec<usize>>>,
    /// Out-of-band document snapshot used by dialog Preview flows
    /// (Scale Options, Rotate Options, Shear Options) — captured at
    /// dialog open, restored on Cancel, cleared on OK. Distinct from
    /// `undo_stack` so preview-driven applies don't pollute undo
    /// history. See SCALE_TOOL.md §Preview.
    preview_doc_snapshot: Option<Document>,
    /// The selection as it stood before a selection tool's press changed it
    /// (`doc.selection.capture`), for the Escape that takes the gesture back.
    /// The drag's own document change goes back with its transaction; a
    /// selection is written outside one, so it needs this.
    kept_selection: Option<crate::document::document::Selection>,
    /// The document as it stood when a live drag began: taken by
    /// [`Model::begin_live_gesture`] at the gesture's first tick, pushed by the next checkpoint (a
    /// transaction or a `snapshot`) in place of the current document, so the
    /// release's commit undoes to before the drag, not to its last tick; and
    /// dropped by undo and redo.
    live_baseline: Option<Checkpoint>,
    /// The one pending agent proposal, if any (docs/AGENT_API.md). While it is
    /// set, `document` shows the proposal applied (a preview) and the proposal
    /// holds the document as it was before; it is in no transaction.
    pending_proposal: Option<Proposal>,
    /// Per-document view state (per ZOOM_TOOL.md §State persistence).
    /// Persists across tab switches within a session; reset to
    /// defaults on document open. Not serialized to disk in Phase 1.
    pub zoom_level: f64,
    pub view_offset_x: f64,
    pub view_offset_y: f64,
    /// Canvas viewport dimensions in screen-space pixels. Updated by
    /// the canvas widget on render / resize. Read by doc.zoom.fit_*
    /// effects to compute the new zoom factor that fits a rect into
    /// the visible canvas area. Defaults match the layout.yaml
    /// canvas_pane default_position width/height.
    pub viewport_w: f64,
    pub viewport_h: f64,
    /// Smart Snapping as it is at this moment: none while it is off or its key
    /// is held. The shell says it before each event of the pointer
    /// (`document::snap::Snapping::now`); without a shell nothing catches.
    pub snapping: Option<crate::document::snap::Snapping>,
    /// True where a step of the view may glide: a window shows this model and
    /// the system does not ask for less motion. The host says so.
    pub may_glide: bool,
    /// The step that is gliding; `zoom_level` and the offsets hold what is shown.
    glide: Option<crate::document::view_glide::Glide>,
}

impl Default for Model {
    fn default() -> Self {
        let document = Document::default();
        let id_index = rebuild_id_index(&document);
        Self {
            document,
            id_index,
            filename: fresh_filename(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            paste_run: None,
            key_watch: None,
            key_watch_seed: None,
            generation: 0,
            in_txn: false,
            batch_action_name: None,
            op_journal: Vec::new(),
            journal_head: 0,
            saved_journal_head: Some(0),
            session_history: None,
            pending_txn: None,
            gesture: None,
            typing: None,
            selected_since_commit: false,
            next_txn_counter: 0,
            versions: Vec::new(),
            default_fill: None,
            default_stroke: Some(Stroke::new(Color::BLACK, 1.0)),
            recent_colors: Vec::new(),
            editing_target: EditingTarget::Content,
            mask_isolation_path: None,
            isolation_stack: Vec::new(),
            layers_collapsed: std::collections::HashSet::new(),
            layers_renaming: None,
            layers_rename_draft: None,
            layers_panel_selection: Vec::new(),
            layers_reveal_seen: None,
            preview_doc_snapshot: None,
            kept_selection: None,
            live_baseline: None,
            pending_proposal: None,
            zoom_level: 1.0,
            view_offset_x: 0.0,
            view_offset_y: 0.0,
            viewport_w: 888.0,
            viewport_h: 900.0,
            snapping: None,
            may_glide: false,
            glide: None,
        }
    }
}

impl Model {
    /// Escape's mask law (OPACITY.md §Preview interactions): "Escape exits
    /// isolation first; a second Escape then leaves mask-editing mode." Clears
    /// `mask_isolation_path` if set, otherwise returns `editing_target` from
    /// `Mask` to `Content`. Returns whether it changed either. One copy, so the
    /// web's key handler and the engine's key door (`ffi_pointer::jas_key_event`,
    /// row 186) cannot disagree on the order.
    pub fn exit_mask_mode_on_escape(&mut self) -> bool {
        if self.mask_isolation_path.is_some() {
            self.mask_isolation_path = None;
            true
        } else if let EditingTarget::Mask(_) = self.editing_target {
            self.editing_target = EditingTarget::Content;
            true
        } else {
            false
        }
    }

    /// Create a new model wrapping `document`. If `filename` is `None`,
    /// allocate a fresh `Untitled-N` placeholder. The provided document
    /// is also recorded as the saved baseline, so [`is_modified`] returns
    /// `false` until something edits it.
    pub fn new(document: Document, filename: Option<String>) -> Self {
        let id_index = rebuild_id_index(&document);
        Self {
            document,
            id_index,
            filename: filename.unwrap_or_else(fresh_filename),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            paste_run: None,
            key_watch: None,
            key_watch_seed: None,
            generation: 0,
            in_txn: false,
            batch_action_name: None,
            op_journal: Vec::new(),
            journal_head: 0,
            saved_journal_head: Some(0),
            session_history: None,
            pending_txn: None,
            gesture: None,
            typing: None,
            selected_since_commit: false,
            next_txn_counter: 0,
            versions: Vec::new(),
            default_fill: None,
            default_stroke: Some(Stroke::new(Color::BLACK, 1.0)),
            recent_colors: Vec::new(),
            editing_target: EditingTarget::Content,
            mask_isolation_path: None,
            isolation_stack: Vec::new(),
            layers_collapsed: std::collections::HashSet::new(),
            layers_renaming: None,
            layers_rename_draft: None,
            layers_panel_selection: Vec::new(),
            layers_reveal_seen: None,
            preview_doc_snapshot: None,
            kept_selection: None,
            live_baseline: None,
            pending_proposal: None,
            zoom_level: 1.0,
            view_offset_x: 0.0,
            view_offset_y: 0.0,
            viewport_w: 888.0,
            viewport_h: 900.0,
            snapping: None,
            may_glide: false,
            glide: None,
        }
    }

    /// The view that is shown.
    pub fn view(&self) -> crate::document::view_glide::View {
        crate::document::view_glide::View { zoom: self.zoom_level, x: self.view_offset_x, y: self.view_offset_y }
    }

    fn show_view(&mut self, v: crate::document::view_glide::View) {
        (self.zoom_level, self.view_offset_x, self.view_offset_y) = (v.zoom, v.x, v.y);
    }

    /// A step that glides is at its end now. Whoever reads or changes the view
    /// next starts from there: a press, a scroll, the next step.
    pub fn finish_glide(&mut self) {
        if let Some(g) = self.glide.take() {
            self.show_view(g.to);
        }
    }

    /// The view has been changed at one stroke; let it glide there from `shown`,
    /// the view before, where it may.
    pub fn glide_from(&mut self, shown: crate::document::view_glide::View) {
        let to = self.view();
        if self.may_glide && shown != to && shown.zoom > 0.0 && to.zoom > 0.0 {
            self.glide = Some(crate::document::view_glide::Glide { from: shown, to, begun: None });
            self.show_view(shown);
        }
    }

    /// True while a step is gliding.
    pub fn is_gliding(&self) -> bool {
        self.glide.is_some()
    }

    /// One frame of the glide, at the time `now` in milliseconds. False when it
    /// has come to its end.
    pub fn step_glide(&mut self, now: f64) -> bool {
        let Some(g) = self.glide.as_mut() else { return false };
        let t = (now - *g.begun.get_or_insert(now)) / crate::document::view_glide::GLIDE_MS;
        let (from, to) = (g.from, g.to);
        self.show_view(crate::document::view_glide::on_the_way(from, to, t));
        if t >= 1.0 {
            self.glide = None;
        }
        t < 1.0
    }

    /// Center the canvas view on the current artboard using the
    /// stored viewport_w / viewport_h. Per ZOOM_TOOL.md
    /// §Document-open behavior: at zoom_level == 1.0 if the artboard
    /// fits, the artboard's bounding box is centered in the
    /// viewport. Otherwise it falls through to `fit_active_artboard`
    /// semantics (which DOES write zoom_level). Used at TabState
    /// construction and the first time the canvas reports its real
    /// viewport size.
    ///
    /// `artboards_panel_selection` is the Artboards panel's selected ids —
    /// what `active_document.current_artboard` resolves against
    /// (ARTBOARDS.md §Selection semantics). It is a REQUIRED parameter
    /// rather than a default: this method used to reach for
    /// `artboards.first()`, which is the same answer only while nothing is
    /// panel-selected, and a defaulted parameter would let a call site
    /// silently keep the old behaviour. Pass `&[]` where there genuinely is
    /// no panel yet (a freshly-constructed tab).
    ///
    /// NO LOCAL COPIES OF THE VIEWPORT PREFERENCES. The fit branch delegates
    /// to `fit_rect_into_viewport` — the same primitive `doc.zoom.fit_rect`
    /// and `fit_active_artboard` run — which reads `min_zoom` / `max_zoom`
    /// from the workspace, and takes its padding from `fit_padding_px`. It
    /// previously carried `let pad = 20.0` and `.clamp(0.1, 64.0)`: literal
    /// copies that agreed with `workspace/preferences.yaml` only because the
    /// shipped values happen to be those numbers.
    pub fn center_view_on_current_artboard(&mut self, artboards_panel_selection: &[String]) {
        let Some(ab) = crate::document::artboard::current_artboard(
            &self.document.artboards, artboards_panel_selection,
        ).cloned() else { return; };
        if self.viewport_w <= 0.0 || self.viewport_h <= 0.0 { return; }
        let z = self.zoom_level;
        // Fit-or-center: if artboard fits at current zoom, center
        // it; otherwise apply fit_active_artboard semantics.
        let fits = ab.width * z <= self.viewport_w && ab.height * z <= self.viewport_h;
        if fits {
            self.view_offset_x = self.viewport_w / 2.0 - (ab.x + ab.width / 2.0) * z;
            self.view_offset_y = self.viewport_h / 2.0 - (ab.y + ab.height / 2.0) * z;
        } else {
            let pad = crate::interpreter::effects::read_pref_number(
                &serde_json::Value::Null, "fit_padding_px", 20.0,
            );
            crate::interpreter::effects::fit_rect_into_viewport(
                self, ab.x, ab.y, ab.width, ab.height, pad,
            );
        }
    }

    /// Borrow the current document. The returned reference is invalidated
    /// by any subsequent mutating call on this model.
    /// Push one isolation level, if `path` names a CONTAINER (a layer or a
    /// group) in the document; returns whether it did (row 211). An empty
    /// `container_id` resolves to the root path and an out-of-range one to
    /// no element; both used to be pushed. The one home for both pushers
    /// (the engine's `list_push` and the web renderer's).
    pub fn push_isolation_level(&mut self, path: Vec<usize>) -> bool {
        let is_container = matches!(self.document().get_element(&path),
            Some(crate::geometry::element::Element::Layer(_))
                | Some(crate::geometry::element::Element::Group(_)));
        if is_container {
            self.isolation_stack.push(path);
        }
        is_container
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    /// Borrow the persistent id->element index paired with the current
    /// document (REFERENCE_GRAPH.md §2.4). Equal to
    /// `rebuild_id_index(self.document())` at all observable points. The
    /// canvas paint path installs this (an O(1) clone) instead of rebuilding
    /// the index per frame.
    pub fn id_index(&self) -> &IdIndex {
        &self.id_index
    }

    /// Push `colour` onto the front of the per-document recent colours,
    /// `list_push`'s semantics (the target `active_document.recent_colors`):
    /// with `unique`, an equal entry moves to the front instead of repeating;
    /// with `max_length`, the list is cut to it. Not undoable, as in both apps.
    pub fn push_recent_color(&mut self, colour: String, unique: bool, max_length: Option<usize>) {
        // One form, `#rrggbb` lowercase, so `unique` finds one colour however
        // it was spelled (the apps' native commits pushed bare `rrggbb`, the
        // YAML route `#rrggbb`). Anything else is kept as given.
        let bare = colour.strip_prefix('#').unwrap_or(&colour);
        let colour = if bare.len() == 6 && bare.chars().all(|c| c.is_ascii_hexdigit()) {
            format!("#{}", bare.to_ascii_lowercase())
        } else {
            colour
        };
        if unique {
            self.recent_colors.retain(|c| *c != colour);
        }
        self.recent_colors.insert(0, colour);
        if let Some(max) = max_length {
            self.recent_colors.truncate(max);
        }
    }

    /// The currently watched Align key object, if any.
    pub fn key_watch(&self) -> Option<&KeyWatch> {
        self.key_watch.as_ref()
    }

    /// The path the host last seeded `key_watch` with (before structural remaps).
    pub fn key_watch_seed(&self) -> Option<&ElementPath> {
        self.key_watch_seed.as_ref()
    }

    /// Register, update, or clear the watched Align key object.
    pub fn set_key_watch(&mut self, watch: Option<KeyWatch>) {
        self.key_watch_seed = watch.as_ref().map(|w| w.path.clone());
        self.key_watch = watch;
    }

    /// The key law after a document write; `old` is the document before it.
    fn watch_key_across(
        &mut self,
        old: &Document,
        remaps: Option<&[crate::document::op_apply::PathRemap]>,
    ) {
        let Some(w) = self.key_watch.as_mut() else { return };
        if w.dropped {
            return;
        }
        if let Some(rms) = remaps {
            let old_path = w.path.clone();
            let mut cur = old_path.clone();
            for rm in rms {
                match rm.map_path(&cur) {
                    Some(next) => cur = next,
                    None => {
                        w.dropped = true;
                        return;
                    }
                }
            }
            let selected = self.document.selection.iter().any(|es| es.path == cur);
            let exists = self.document.get_element(&cur).is_some();
            if selected && exists {
                w.path = cur;
            } else {
                w.dropped = true;
            }
            return;
        }
        if old.selection == self.document.selection {
            return;
        }
        let selected = self.document.selection.iter().any(|es| es.path == w.path);
        let same = match (old.get_element(&w.path), self.document.get_element(&w.path)) {
            (Some(a), Some(b)) => std::ptr::eq(a, b) || a == b,
            _ => false,
        };
        if !(selected && same) {
            w.dropped = true;
        }
    }

    /// What every document replacement asks of the things that point into it;
    /// `old` is the document before it.
    fn watch_across(&mut self, old: &Document) {
        self.watch_key_across(old, None);
        self.watch_typing_across(old, None);
    }

    /// Apply structural `remaps` to focus paths (`editing_target`,
    /// `mask_isolation_path`, and `typing.path`), closing any whose target was
    /// deleted (never clamping to a neighbour), then run the typing & key
    /// watches against the remapped path.
    fn apply_focus_remaps_and_watch(
        &mut self,
        old: &Document,
        remaps: &[crate::document::op_apply::PathRemap],
    ) {
        let chain = |path: &[usize]| -> Option<ElementPath> {
            let mut cur = path.to_vec();
            for rm in remaps {
                cur = rm.map_path(&cur)?;
            }
            Some(cur)
        };

        if let EditingTarget::Mask(ref p) = self.editing_target {
            match chain(p) {
                Some(np) if self.document.get_element(&np).and_then(|e| e.common().mask.as_ref()).is_some() => {
                    self.editing_target = EditingTarget::Mask(np);
                }
                _ => {
                    self.editing_target = EditingTarget::Content;
                }
            }
        }

        if let Some(ref p) = self.mask_isolation_path {
            self.mask_isolation_path = chain(p).filter(|np| {
                self.document.get_element(np).and_then(|e| e.common().mask.as_ref()).is_some()
            });
        }

        if !remaps.is_empty() {
            if !self.layers_collapsed.is_empty() {
                self.layers_collapsed = self
                    .layers_collapsed
                    .iter()
                    .filter_map(|p| chain(p))
                    .collect();
            }
            if let Some(ref p) = self.layers_renaming {
                self.layers_renaming = chain(p);
                if self.layers_renaming.is_none() {
                    self.layers_rename_draft = None;
                }
            }
            if !self.isolation_stack.is_empty() {
                let mut next_iso = Vec::with_capacity(self.isolation_stack.len());
                for p in &self.isolation_stack {
                    match chain(p) {
                        Some(np) => next_iso.push(np),
                        None => break,
                    }
                }
                self.isolation_stack = next_iso;
            }
            if !self.layers_panel_selection.is_empty() {
                let mut next_sel = Vec::with_capacity(self.layers_panel_selection.len());
                for p in &self.layers_panel_selection {
                    if let Some(np) = chain(p) && !next_sel.contains(&np) {
                        next_sel.push(np);
                    }
                }
                self.layers_panel_selection = next_sel;
            }
            if let Some(ref seen) = self.layers_reveal_seen {
                let mut next_seen: Vec<Vec<usize>> = seen
                    .iter()
                    .filter_map(|p| chain(p))
                    .collect();
                next_seen.sort();
                self.layers_reveal_seen = Some(next_seen);
            }
        }

        let rms = if remaps.is_empty() { None } else { Some(remaps) };
        self.watch_key_across(old, rms);
        self.watch_typing_across(old, rms);
    }

    /// The typing law after a write that is not the session's own
    /// (TYPE_TOOL.md, Other commands while typing): typing goes on only while
    /// its text is there to type in, with the letters it had, the selection is
    /// the one it had (or the remapped selection across a structural edit), and
    /// the text is neither hidden nor locked.
    fn watch_typing_across(
        &mut self,
        old: &Document,
        remaps: Option<&[crate::document::op_apply::PathRemap]>,
    ) {
        use crate::geometry::element::{Element, Visibility};
        let Some(t) = &self.typing else { return };
        let old_path = t.path.borrow().clone();
        let new_path = if let Some(rms) = remaps {
            let mut cur = old_path.clone();
            let mut alive = true;
            for rm in rms {
                match rm.map_path(&cur) {
                    Some(next) => cur = next,
                    None => {
                        alive = false;
                        break;
                    }
                }
            }
            if !alive {
                self.end_typing();
                return;
            }
            cur
        } else {
            old_path.clone()
        };
        let letters = |d: &Document, p: &ElementPath| match d.get_element(p) {
            Some(Element::Text(e)) => Some(e.content()),
            Some(Element::TextPath(e)) => Some(e.content()),
            _ => None,
        };
        let doc = &self.document;
        let sel_ok = if remaps.is_some() {
            true
        } else {
            doc.selection == old.selection
        };
        if letters(doc, &new_path).is_some_and(|now| Some(now) == letters(old, &old_path))
            && sel_ok
            && doc.effective_visibility(&new_path) != Visibility::Invisible
            && !doc.effective_locked(&new_path)
        {
            *t.path.borrow_mut() = new_path;
            return;
        }
        self.end_typing();
    }

    /// Monotonically increasing counter bumped on every document mutation.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// True while an undoable transaction is open. Lets a reentrant effect
    /// runner decide whether IT opened the transaction (and so should commit
    /// it) versus running nested inside an already-open one (OP_LOG.md
    /// Increment 1, sub-step 5).
    pub fn in_txn(&self) -> bool {
        self.in_txn
    }

    /// The frame in which the canvas shows the mask of the element at `path`:
    /// that of the drawing, and none while the mask is isolated, which is
    /// painted under its own transform alone (CANVAS.md, *A mask isolated*).
    pub fn seen_mask_frame(&self, path: &[usize]) -> Option<crate::geometry::element::Transform> {
        if self.mask_isolation_path.as_deref() == Some(path) {
            return None;
        }
        self.document().mask_frame(path)
    }

    /// Whether a drawing tool has nowhere to draw: the active layer refuses it,
    /// and no mask is being edited, which would take it instead (one whose
    /// subtree is no container takes nothing).
    pub fn drawing_refused(&self) -> bool {
        let mask_takes_it = matches!(&self.editing_target, EditingTarget::Mask(path)
            if self.document().get_element(path).and_then(|e| e.common().mask.as_ref())
                .is_some_and(|m| m.subtree.children().is_some()));
        !mask_takes_it && self.document().active_layer_refuses_drawing()
    }

    /// The document as it was when the open transaction began; the document
    /// itself when none is open.
    pub fn document_before_txn(&self) -> &Document {
        match self.undo_stack.last() {
            Some(checkpoint) if self.in_txn => &checkpoint.doc,
            _ => self.document(),
        }
    }

    /// True if a plain (unremapped) document write moved, removed, wrapped, or
    /// unwrapped an open focus path (or shifted its ancestor container in a way
    /// that is not a pure end-append). Checked by `debug_assert!` in
    /// `set_document` and `edit_document` so any future structural writer that
    /// forgets `edit_document_with_remap` fails immediately in test builds.
    pub(crate) fn plain_write_moved_open_focus(&self, new_doc: &Document) -> bool {
        use crate::geometry::element::Element;
        use crate::geometry::live::LiveVariant;

        let mut open_paths: Vec<ElementPath> = Vec::new();
        if let EditingTarget::Mask(ref p) = self.editing_target {
            open_paths.push(p.clone());
        }
        if let Some(ref p) = self.mask_isolation_path {
            open_paths.push(p.clone());
        }
        if let Some(ref t) = self.typing {
            open_paths.push(t.path.borrow().clone());
        }
        if let Some(ref w) = self.key_watch
            && !w.dropped
        {
            open_paths.push(w.path.clone());
        }
        if open_paths.is_empty() {
            return false;
        }

        fn slot_unchanged_or_appended(old_el: &Element, new_el: &Element) -> bool {
            if old_el == new_el {
                return true;
            }
            if std::mem::discriminant(old_el) != std::mem::discriminant(new_el) {
                return false;
            }
            if old_el.common().id != new_el.common().id {
                return false;
            }
            match (old_el, new_el) {
                (Element::Layer(ol), Element::Layer(nl)) => {
                    ol.common.name == nl.common.name
                        && nl.children.len() >= ol.children.len()
                        && ol
                            .children
                            .iter()
                            .zip(nl.children.iter())
                            .all(|(oc, nc)| slot_unchanged_or_appended(oc, nc))
                }
                (Element::Group(og), Element::Group(ng)) => {
                    ng.children.len() >= og.children.len()
                        && og
                            .children
                            .iter()
                            .zip(ng.children.iter())
                            .all(|(oc, nc)| slot_unchanged_or_appended(oc, nc))
                }
                _ => false,
            }
        }

        let old_doc = &self.document;
        for p in &open_paths {
            let Some(old_el) = old_doc.get_element(p) else {
                continue;
            };
            let Some(new_el) = new_doc.get_element(p) else {
                return true;
            };
            for d in 0..p.len() {
                let idx = p[d];
                if d == 0 {
                    if new_doc.layers.len() < old_doc.layers.len() {
                        return true;
                    }
                    if new_doc.layers.len() > old_doc.layers.len() {
                        for i in 0..idx {
                            if !slot_unchanged_or_appended(&old_doc.layers[i], &new_doc.layers[i]) {
                                return true;
                            }
                        }
                        let (oi, ni) = (&old_doc.layers[idx], &new_doc.layers[idx]);
                        if d + 1 < p.len() {
                            if std::mem::discriminant(oi) != std::mem::discriminant(ni)
                                || oi.common().id != ni.common().id
                                || oi.common().name != ni.common().name
                            {
                                return true;
                            }
                        } else if !slot_unchanged_or_appended(oi, ni)
                            && (oi.common().id.is_none() || oi.common().id != ni.common().id)
                        {
                            return true;
                        }
                    }
                } else {
                    let prefix = p[..d].to_vec();
                    let old_kids = old_doc
                        .get_element(&prefix)
                        .and_then(|e| e.path_children())
                        .unwrap_or(&[]);
                    let new_kids = new_doc
                        .get_element(&prefix)
                        .and_then(|e| e.path_children())
                        .unwrap_or(&[]);
                    if new_kids.len() < old_kids.len() {
                        return true;
                    }
                    if new_kids.len() > old_kids.len() {
                        for i in 0..idx {
                            if !slot_unchanged_or_appended(&old_kids[i], &new_kids[i]) {
                                return true;
                            }
                        }
                        let (oi, ni) = (&*old_kids[idx], &*new_kids[idx]);
                        if d + 1 < p.len() {
                            let same_layer_name = !matches!(oi, Element::Layer(_))
                                || oi.common().name == ni.common().name;
                            if std::mem::discriminant(oi) != std::mem::discriminant(ni)
                                || oi.common().id != ni.common().id
                                || !same_layer_name
                            {
                                return true;
                            }
                        } else if !slot_unchanged_or_appended(oi, ni)
                            && (oi.common().id.is_none() || oi.common().id != ni.common().id)
                        {
                            return true;
                        }
                    }
                }
            }
            for d in 1..=p.len() {
                let q = p[..d].to_vec();
                let (Some(oe), Some(ne)) = (old_doc.get_element(&q), new_doc.get_element(&q)) else {
                    return true;
                };
                let oe_tr = matches!(oe, Element::Live(LiveVariant::Transformed(_)));
                let ne_tr = matches!(ne, Element::Live(LiveVariant::Transformed(_)));
                if oe_tr != ne_tr {
                    return true;
                }
                let oe_ref = matches!(oe, Element::Live(LiveVariant::Reference(_)));
                if oe.is_group() != ne.is_group() && !oe_ref {
                    return true;
                }
            }
            if let Some(old_id) = old_el.common().id.as_deref()
                && new_el.common().id.as_deref() != Some(old_id)
                && new_doc.element_ids().contains(old_id)
            {
                return true;
            }
        }
        false
    }

    /// Replace the current document, update the paired id->element index
    /// incrementally (O(changed)), and bump the modification generation.
    /// Callers that want this change to be undoable should open a transaction
    /// ([`begin_txn`]/[`commit_txn`] or [`with_txn`]) first; `set_document`
    /// itself does not push onto the undo stack.
    ///
    /// This is the committing write for UNDOABLE mutations. The
    /// `debug_assert!(self.in_txn)` below is LIVE (OP_LOG.md Increment 1, enforced
    /// chokepoint): any undoable edit that skipped the transaction bracket fails
    /// the test suite, so the journal is complete by construction. Sanctioned
    /// non-undoable writes use [`set_document_unbracketed`] instead (stating an
    /// intent; it never asserts on the bracket); self-bracketing mutators use
    /// [`edit_document`].
    ///
    /// Bracket-violation semantics (Arc 1 S1c, ratified 2026-07-22):
    /// - debug/CI: the `debug_assert!` is the referee — a stray un-bracketed
    ///   undoable write panics and fails the suite.
    /// - release (`debug_assert!` stripped): the failure guarded here is a
    ///   MISSING JOURNAL/UNDO CHECKPOINT, not byte corruption — the write
    ///   itself executes correctly either way, and a release panic in wasm is
    ///   a frozen tab. So the fall-through below logs loudly and
    ///   self-brackets the stray write ([`edit_document`] semantics): the
    ///   journal stays complete and the app survives. Swift `setDocument`
    ///   mirrors both halves.
    pub fn set_document(&mut self, doc: Document) {
        debug_assert!(
            self.in_txn,
            "set_document outside a transaction: undoable edits use begin_txn/\
             commit_txn or with_txn; Controller mutators use edit_document; \
             non-undoable writes (selection, preview, live-drag, test setup) use \
             set_document_unbracketed.",
        );
        debug_assert!(
            !self.plain_write_moved_open_focus(&doc),
            "set_document moved or removed an open focus path without a PathRemap: \
             use edit_document_with_remap for structural edits.",
        );
        #[cfg(not(debug_assertions))]
        if !self.in_txn {
            // Release fail-safe (S1c): log loudly, then self-bracket so the
            // stray write still lands as a complete one-step transaction.
            let msg = "jas: set_document called outside a transaction; \
                       self-bracketing the stray write (journal-complete \
                       fail-safe, see model.rs set_document)";
            #[cfg(all(target_arch = "wasm32", feature = "web"))]
            web_sys::console::error_1(&msg.into());
            #[cfg(not(all(target_arch = "wasm32", feature = "web")))]
            eprintln!("{msg}");
            self.edit_document(doc);
            return;
        }
        self.write_document(doc);
    }

    /// Self-bracketing undoable write: if no transaction is open, wrap this edit
    /// in its own begin/commit (one undo step); if one is already open, just
    /// write (joining the caller's transaction). This is what `Controller`
    /// mutators use, so a standalone call (e.g. a unit test, or a direct
    /// Controller call) is a complete one-step undo, while the same method
    /// called inside a UI `with_txn`/`begin_txn` joins that action — production
    /// behavior is unchanged, and no test needs an explicit bracket. Distinct
    /// from `set_document` (which asserts a transaction is already open, for the
    /// direct UI write paths) and `set_document_unbracketed` (non-undoable).
    pub fn edit_document(&mut self, doc: Document) {
        debug_assert!(
            !self.plain_write_moved_open_focus(&doc),
            "edit_document moved or removed an open focus path without a PathRemap: \
             use edit_document_with_remap for structural edits.",
        );
        let opened = !self.in_txn;
        if opened {
            self.begin_txn();
        }
        self.write_document(doc);
        if opened {
            self.commit_txn();
        }
    }

    /// Structural edit write: updates `document` while remapping focus paths
    /// (`editing_target`, `mask_isolation_path`, `typing`) via `remap` and
    /// recording `remap` on the transaction so undo/redo keep them aligned.
    pub fn edit_document_with_remap(
        &mut self,
        doc: Document,
        remap: crate::document::op_apply::PathRemap,
    ) {
        let opened = !self.in_txn;
        if opened {
            self.begin_txn();
        }
        if let Some(p) = self.pending_txn.as_mut() {
            p.remaps.push(remap.clone());
        }
        self.write_document_with_remaps(doc, &[remap]);
        if opened {
            self.commit_txn();
        }
    }

    /// Committing write for sanctioned NON-undoable mutations — selection-only
    /// changes, dialog-preview re-apply, and live drag (OP_LOG.md §7/§8). Same
    /// effect as [`set_document`] but the distinct name is what lets the live
    /// `in_txn` guard in [`set_document`] tell "deliberately not undoable" from
    /// "forgot to open a transaction": this path never asserts on `in_txn`.
    ///
    /// Every caller states WHY the write is deliberately not undoable via
    /// `intent` (see [`NonUndoableIntent`] for the frozen variant list and the
    /// call-site census). Intents with a cheap invariant get debug-only teeth:
    /// `TestOnly` is unreachable from production builds, and `Selection`
    /// validates that the write really is selection-only. Both checks are
    /// debug/CI-only (never promoted to release — the O(document) compare
    /// shares the cost class of the existing debug id-index-rebuild gate).
    ///
    /// Every selection the artist makes is written here, so here it is made
    /// [`outermost`] (LAYER_STRUCTURE.md §16.4), whoever built it.
    pub fn set_document_unbracketed(&mut self, mut doc: Document, intent: NonUndoableIntent) {
        match intent {
            NonUndoableIntent::TestOnly => {
                debug_assert!(
                    cfg!(test),
                    "NonUndoableIntent::TestOnly passed outside a test build: \
                     production writes must use Selection / PreviewReapply / \
                     LiveDrag (test code uses set_document_for_test).",
                );
            }
            NonUndoableIntent::Selection => {
                outermost(&mut doc.selection);
                // Debug-only teeth: a Selection-intent write may change ONLY
                // the `selection` field. Document has no derived PartialEq, so
                // compare every other field explicitly (all are PartialEq).
                debug_assert!(
                    differs_only_in_selection(&self.document, &doc),
                    "NonUndoableIntent::Selection write differs from the old \
                     document outside selection state: reclassify the intent \
                     (or bracket the edit) instead of widening Selection.",
                );
                if !self.in_txn && doc.selection != self.document.selection {
                    self.selected_since_commit = true;
                }
            }
            NonUndoableIntent::ActiveLayer => {
                debug_assert!(
                    differs_only_in_active_layer(&self.document, &doc),
                    "NonUndoableIntent::ActiveLayer write differs from the old \
                     document outside `selected_layer`: reclassify the intent \
                     (or bracket the edit) instead of widening ActiveLayer.",
                );
            }
            NonUndoableIntent::PreviewReapply | NonUndoableIntent::LiveDrag => {}
        }
        self.write_document(doc);
    }

    /// Test-fixture seeding write: the `#[cfg(test)]`-only front door to the
    /// unbracketed channel, so the ~46 test-setup call sites carry no intent
    /// churn and production code can never reach the `TestOnly` intent (the
    /// helper does not exist outside test builds; the intent itself is
    /// additionally debug-asserted against `cfg!(test)`).
    #[cfg(test)]
    pub fn set_document_for_test(&mut self, doc: Document) {
        self.set_document_unbracketed(doc, NonUndoableIntent::TestOnly);
    }

    /// The committing write for every NON-HISTORY-NAV document mutation:
    /// incrementally update the paired index (O(changed)), overwrite, gate
    /// `id_index == rebuild`, bump the generation. [`set_document`],
    /// [`edit_document`], [`set_document_unbracketed`], and
    /// [`restore_preview_snapshot`] all funnel here. The invariant is "all
    /// non-history-nav writes funnel through `write_document`" — NOT "exactly
    /// one place writes `self.document`": [`undo`] / [`redo`] deliberately
    /// bypass this funnel because they restore the SNAPSHOT-CARRIED paired
    /// index in O(1) instead of recomputing it (and [`abort_txn`] rolls back
    /// the same way).
    fn write_document(&mut self, doc: Document) {
        self.id_index = incremental_update_index(
            std::mem::take(&mut self.id_index),
            &self.document, // old
            &doc,           // new
        );
        let old = std::mem::replace(&mut self.document, doc);
        debug_assert!(
            self.id_index == rebuild_id_index(&self.document),
            "id index diverged from rebuild after write_document",
        );
        self.generation += 1;
        self.watch_across(&old);
    }

    fn write_document_with_remaps(
        &mut self,
        doc: Document,
        remaps: &[crate::document::op_apply::PathRemap],
    ) {
        self.id_index = incremental_update_index(
            std::mem::take(&mut self.id_index),
            &self.document,
            &doc,
        );
        let old = std::mem::replace(&mut self.document, doc);
        debug_assert!(
            self.id_index == rebuild_id_index(&self.document),
            "id index diverged from rebuild after write_document_with_remaps",
        );
        self.generation += 1;
        self.apply_focus_remaps_and_watch(&old, remaps);
    }

    /// Capture the current document into the preview snapshot slot,
    /// independently of the undo stack. Used by dialog Preview flows
    /// (Scale / Rotate / Shear) to enable apply-on-change without
    /// polluting undo history. Idempotent — overwrites any prior
    /// preview snapshot.
    pub fn capture_preview_snapshot(&mut self) {
        self.preview_doc_snapshot = Some(self.document.clone());
        if let Some(p) = self.pending_txn.as_mut() {
            p.ops_at_preview = Some(p.ops.len());
        }
    }

    /// Restore the preview snapshot if present. The captured document
    /// replaces the current one (no undo entry is pushed); the snapshot
    /// is left in place so subsequent restore calls remain idempotent.
    /// No-op when no snapshot is captured. Funnels through
    /// [`write_document`] like every other non-history-nav write. Inside the
    /// transaction that captured it, the ops run since are undone with the
    /// document, so they leave the record too and it still replays.
    pub fn restore_preview_snapshot(&mut self) {
        if let Some(doc) = self.preview_doc_snapshot.clone() {
            self.write_document(doc);
            if let Some(p) = self.pending_txn.as_mut()
                && let Some(n) = p.ops_at_preview
            {
                p.ops.truncate(n);
            }
        }
    }

    /// Drop the preview snapshot without restoring. OK actions call
    /// this so subsequent close_dialog flows do not revert.
    pub fn clear_preview_snapshot(&mut self) {
        self.preview_doc_snapshot = None;
    }

    /// Keep the selection as it is now, for [`Model::restore_selection`].
    pub fn capture_selection(&mut self) {
        self.kept_selection = Some(self.document.selection.clone());
    }

    /// Select again what [`Model::capture_selection`] kept, less any element
    /// that is no longer there. Used once: a second call does nothing. No
    /// undo step, as for every write that only selects.
    pub fn restore_selection(&mut self) {
        let Some(kept) = self.kept_selection.take() else { return };
        let mut doc = self.document.clone();
        doc.selection = kept.into_iter()
            .filter(|es| doc.get_element(&es.path).is_some())
            .collect();
        self.set_document_unbracketed(doc, NonUndoableIntent::Selection);
    }

    /// True iff a preview snapshot is currently captured.
    pub fn has_preview_snapshot(&self) -> bool {
        self.preview_doc_snapshot.is_some()
    }

    /// Capture the current (document, index, paste run) as one [`Checkpoint`].
    /// THE ONLY place a checkpoint is built, so a future field that must ride
    /// undo is added in exactly one spot — and, being a named struct, cannot be
    /// dropped by a destructuring caller.
    /// Begin (or continue) a live drag that takes no checkpoint of its own at
    /// its start: keep the document as it is now, unless a baseline is
    /// already pending, so the drag's commit undoes to here. The colour
    /// picker's per-tick writes call it (`map_selection_fill_live`). A drag
    /// whose commit first restores the document it started from, as the
    /// artboard tool's does, must NOT: its undo step is already the right one,
    /// and a baseline left pending would be spent by the NEXT edit, undoing
    /// that edit back past the drag.
    pub fn begin_live_gesture(&mut self) {
        if self.live_baseline.is_none() {
            self.live_baseline = Some(self.checkpoint());
        }
    }

    /// Whether a live drag's baseline is pending: a drag has moved the
    /// document and its commit has not yet taken the undo step.
    pub fn has_live_gesture(&self) -> bool {
        self.live_baseline.is_some()
    }

    /// The checkpoint an EDIT pushes: the live drag's baseline when one is
    /// pending (consumed here), otherwise the current document.
    fn edit_checkpoint(&mut self) -> Checkpoint {
        self.live_baseline.take().unwrap_or_else(|| self.checkpoint())
    }

    fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            doc: self.document.clone(),
            index: self.id_index.clone(),
            paste_run: self.paste_run.clone(),
            remaps: Vec::new(),
        }
    }

    /// The effective offset for a paste of `payload` whose BASE STEP is `base`
    /// (`workspace/actions.yaml` §paste). The Nth consecutive paste of one
    /// payload travels `N * base`.
    ///
    /// `base == 0.0` is `paste_in_place`, which is ruled to apply no offset and
    /// to stay OUTSIDE the run: its copy lands on the source, which is not a run
    /// slot, so it neither advances the run nor restarts it.
    ///
    /// Paired with [`Model::advance_paste_run`], which must be called with the
    /// same `payload` and `base` after the write lands. The two together are the
    /// ONLY places the run moves, in either port.
    pub fn paste_run_offset(&self, payload: &str, base: f64) -> f64 {
        if base == 0.0 {
            return 0.0;
        }
        base * f64::from(self.paste_run_count_for(payload) + 1)
    }

    /// How many consecutive offset pastes of `payload` have already landed — 0
    /// when the run is empty or is counting something else, which is the reset
    /// rule in one expression: the run is keyed to WHAT is pasted.
    pub fn paste_run_count_for(&self, payload: &str) -> u32 {
        match &self.paste_run {
            Some(r) if r.payload == payload => r.count,
            _ => 0,
        }
    }

    /// Record that a paste of `payload` landed. Called ONLY after a paste that
    /// actually changed the document — a paste that lands nothing must not
    /// advance the run — and only for a paste that applied an offset, since
    /// `paste_in_place` (`base == 0.0`) does not participate.
    pub fn advance_paste_run(&mut self, payload: &str, base: f64) {
        if base == 0.0 {
            return;
        }
        let count = self.paste_run_count_for(payload) + 1;
        self.paste_run = Some(PasteRun {
            payload: payload.to_string(),
            count,
        });
    }

    /// Push the current document onto the undo stack and clear the redo
    /// stack. Tools should call this exactly once per user-visible action,
    /// before mutating the document. The undo stack is capped at
    /// `MAX_UNDO` entries; older snapshots are silently dropped.
    pub fn snapshot(&mut self) {
        // Pair the index with the document on the stack so undo/redo restore
        // it in O(1) without a rebuild (rpds clone is O(1) structure sharing).
        let checkpoint = self.edit_checkpoint();
        self.undo_stack.push(checkpoint);
        if self.undo_stack.len() > MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    /// Restore the most recently snapshotted document, moving the current
    /// document onto the redo stack. No-op if the undo stack is empty.
    pub fn undo(&mut self) {
        // History navigation bypasses `begin_txn`, so it withdraws a pending
        // proposal itself: otherwise a later accept would restore the document
        // held before the undo and silently revert it (law `undo_withdraws`).
        self.withdraw_proposal();
        // History navigation ends any open edit context: what a drag or a
        // typing session has done so far becomes a step, and Undo takes back
        // that one. The drag itself is over then, though its button is down.
        self.settle();
        if let Some(g) = self.gesture.as_mut().filter(|g| g.holds) {
            g.over = true;
        }
        // History navigation abandons a live drag: its baseline describes a
        // document that is no longer the one being edited.
        self.live_baseline = None;
        if let Some(prev) = self.undo_stack.pop() {
            let mut redo_chk = self.checkpoint();
            redo_chk.remaps = prev.remaps.clone();
            self.redo_stack.push(redo_chk);
            let old = std::mem::replace(&mut self.document, prev.doc);
            self.id_index = prev.index;
            // The paste run rides the checkpoint, so undoing a paste restores
            // the count that paste incremented: the next paste lands exactly
            // where the undone one did (undo-then-paste == redo), instead of
            // skipping a slot and leaving a hole the artist cannot fill.
            self.paste_run = prev.paste_run;
            debug_assert!(
                self.id_index == rebuild_id_index(&self.document),
                "id index diverged from rebuild after undo",
            );
            self.generation += 1;
            let inv: Vec<_> = prev.remaps.iter().rev().map(|r| r.inverse()).collect();
            self.apply_focus_remaps_and_watch(&old, &inv);
            // Move the journal cursor back one transaction (OP_LOG.md §5). Only
            // when a checkpoint was actually popped, so a no-op undo at the
            // stack floor does not desync the cursor.
            if self.journal_head > 0 {
                self.journal_head -= 1;
            }
        }
    }

    /// Re-apply the most recently undone document, moving the current
    /// document back onto the undo stack. No-op if the redo stack is
    /// empty (e.g. after any new edit, which clears redo).
    pub fn redo(&mut self) {
        self.withdraw_proposal();
        self.settle();
        self.live_baseline = None;
        if let Some(next) = self.redo_stack.pop() {
            let mut undo_chk = self.checkpoint();
            undo_chk.remaps = next.remaps.clone();
            self.undo_stack.push(undo_chk);
            let old = std::mem::replace(&mut self.document, next.doc);
            self.id_index = next.index;
            // Mirror of undo: redo restores the run as it stood after the redone
            // transaction, so a further paste continues rather than re-landing.
            self.paste_run = next.paste_run;
            debug_assert!(
                self.id_index == rebuild_id_index(&self.document),
                "id index diverged from rebuild after redo",
            );
            self.generation += 1;
            self.apply_focus_remaps_and_watch(&old, &next.remaps);
            // Advance the journal cursor one transaction (OP_LOG.md §5), bounded
            // by the journal length so a no-op redo cannot overrun.
            if self.journal_head < self.op_journal.len() {
                self.journal_head += 1;
            }
        }
    }

    /// A typing session's own (can undo, can redo), set by the text tools while
    /// one is open and `None` otherwise (row 532).
    pub fn set_session_history(&mut self, history: Option<(bool, bool)>) {
        self.session_history = history;
    }

    /// What the Edit menu's Undo and Redo can do NOW, the one answer every menu
    /// shows: the typing session's history while text is being typed, because
    /// both commands are the session's then (TYPE_TOOL.md), else the document's.
    pub fn edit_history(&self) -> (bool, bool) {
        self.session_history.unwrap_or((self.can_undo(), self.can_redo()))
    }

    /// True if there is at least one snapshot available to [`undo`]. An open
    /// transaction that has changed nothing yet is not one.
    pub fn can_undo(&self) -> bool {
        let idle = self.open_txn().is_some() && !self.has_open_edits();
        self.undo_stack.len() > usize::from(idle)
    }

    /// True if there is at least one undone snapshot available to [`redo`].
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty() && !self.has_open_edits()
    }

    /// True if the document has unsaved committed edits. The unified
    /// OP_LOG.md §5/§9 semantics: the cursor is not at the saved point, the
    /// journal **cursor** rather than a monotonic counter — so an undo back to
    /// the saved point reads as not-modified, and a non-undoable write
    /// (selection / preview / live-drag, via `set_document_unbracketed`) does
    /// not mark the document modified (it moves no transaction). What a drag or
    /// a typing session has changed counts before it ends: closing the document
    /// then would lose it (row 531).
    pub fn is_modified(&self) -> bool {
        self.saved_journal_head != Some(self.journal_head) || self.has_open_edits()
    }

    /// `active_document.has_filename` (`runtime_contexts.yaml`): the document has
    /// been saved to a file. `Untitled-N` is the name until then, and the empty
    /// name is that of no document at all.
    pub fn has_filename(&self) -> bool {
        !self.filename.is_empty() && !self.filename.starts_with("Untitled-")
    }

    /// Record the current journal cursor as the on-disk baseline, after which
    /// [`is_modified`] returns `false` until the next committed edit (or until
    /// undo/redo move the cursor off this point). Call after a successful save.
    ///
    /// The file holds what an open drag or typing session has done so far, so
    /// that is committed first and the baseline is after it.
    pub fn mark_saved(&mut self) {
        self.settle();
        self.saved_journal_head = Some(self.journal_head);
    }

    /// Say that no file holds this document: it is modified, whatever is undone
    /// or redone, until the next [`Model::mark_saved`]. For a drawing that comes back
    /// from the last session with its changes still unsaved.
    pub fn mark_unsaved(&mut self) {
        self.saved_journal_head = None;
    }

    /// The journal cursor — the number of transactions currently applied
    /// (0..=journal length). Test/inspection accessor.
    pub fn journal_head(&self) -> usize {
        self.journal_head
    }

    /// The Transaction journal (OP_LOG.md §5). Test/inspection accessor.
    pub fn journal(&self) -> &[Transaction] {
        &self.op_journal
    }

    /// Append a primitive op to the open transaction's record (OP_LOG.md §5):
    /// the `op_apply` path calls this as each op is applied, so `commit_txn`
    /// finalizes a transaction whose `ops` replay to the same document — the
    /// `checkpoint_equivalence` gate (§6). No-op when no transaction is open
    /// (an op applied outside any bracket is not journaled), so this is safe to
    /// call unconditionally from the dispatcher.
    ///
    /// In a gesture's transaction a move that goes on with the last one is added
    /// to it, so a drag's record is one move however many frames it took.
    pub fn record_op(&mut self, op: PrimitiveOp) {
        if let Some(p) = self.pending_txn.as_mut() {
            let since_preview = p.ops.len() > p.ops_at_preview.unwrap_or(0);
            if p.held && since_preview && p.ops.last_mut().is_some_and(|last| continue_move(last, &op)) {
                return;
            }
            p.ops.push(op);
        }
    }

    /// Set the open transaction's artist/AI-legible name (an `actions.yaml`
    /// verb). No-op when no transaction is open. Used by the `op_apply` path /
    /// action dispatch to label the transaction for the semantic-summary
    /// surface (OP_LOG.md §5).
    pub fn name_txn(&mut self, name: &str) {
        if let Some(p) = self.pending_txn.as_mut() {
            p.name = Some(name.to_string());
        }
    }

    // --- Versioning labels (OP_LOG.md Increment 3a / VISION.md §6.9) -------

    /// Mark the current document state as a named version point. Stores the
    /// document + paired index (so `restore_version` is O(1) and sound even
    /// though production transactions are opaque) and writes `label` onto the
    /// journal's transaction at the current head (the field reserved in
    /// Increment 2), so the label serializes into the journal artifact. Naming
    /// is idempotent: re-labeling an existing name re-points it here.
    pub fn label_version(&mut self, name: &str) {
        self.settle();
        // Stamp the label onto the most-recent committed transaction, if any
        // (a version at the origin labels no transaction).
        if self.journal_head > 0 {
            if let Some(t) = self.op_journal.get_mut(self.journal_head - 1) {
                t.label = Some(name.to_string());
            }
        }
        let version = Version {
            label: name.to_string(),
            journal_head: self.journal_head,
            document: self.document.clone(),
            id_index: self.id_index.clone(),
        };
        if let Some(existing) = self.versions.iter_mut().find(|v| v.label == name) {
            *existing = version;
        } else {
            self.versions.push(version);
        }
    }

    /// The named version points, in creation order. Test/inspection accessor.
    pub fn versions(&self) -> &[Version] {
        &self.versions
    }

    /// Restore the document to a named version. This is an ordinary undoable
    /// edit (one transaction "restore version N"), so it stays on the linear
    /// undo/redo timeline rather than jumping the cursor non-linearly; the
    /// no-op rule makes restoring to the already-current state a no-op. Returns
    /// false if no such version exists.
    ///
    /// It names only a transaction it opens (row 449), as [`Self::with_txn`]
    /// commits only one it opens: reached inside an open transaction, it joins
    /// it and the caller's name stands.
    pub fn restore_version(&mut self, name: &str) -> bool {
        let Some(version) = self.versions.iter().find(|v| v.label == name) else {
            return false;
        };
        let doc = version.document.clone();
        let opens = !self.in_txn;
        self.with_txn(|m| {
            if opens {
                m.name_txn(&format!("restore version {}", name));
            }
            m.set_document(doc);
        });
        true
    }

    // --- Transaction bracket (OP_LOG.md Increment 1) ----------------------
    //
    // The operation-log spine consolidates every undoable mutation through one
    // bracket: `begin_txn()` captures the pre-edit checkpoint, the caller commits
    // the edit via `set_document`, and `commit_txn()` finalizes (relocating the
    // redo-clear here, off of `snapshot()`). This is the bool-primitive form:
    // `begin_txn` is idempotent while a transaction is already open, so a session
    // that calls it on every keystroke (e.g. the type tools) still pushes exactly
    // one checkpoint per session and commits once at the end — without holding a
    // borrowing guard across event-handler calls (which Rust's borrow rules make
    // impractical). `with_txn` is the scoped one-shot form. Nothing calls these
    // yet in this sub-step; the existing `snapshot()` path is untouched, so undo
    // behavior is byte-identical until the call sites migrate.

    /// Open an undoable transaction: push the pre-edit checkpoint (the document
    /// and its paired index) onto the undo stack, exactly like [`snapshot`] but
    /// WITHOUT clearing the redo stack — the redo-clear happens at
    /// [`commit_txn`], so a new edit clears redo only once the edit commits.
    /// Idempotent while a transaction is already open (a nested `begin_txn` is a
    /// no-op), so many edits can ride one checkpoint.
    pub fn begin_txn(&mut self) {
        if self.in_txn {
            return;
        }
        self.settle();
        // An artist edit withdraws a pending proposal BEFORE its checkpoint is
        // taken, so the edit applies to the document the artist saw before the
        // preview, never on top of it (docs/AGENT_API.md §2: withdraw, never
        // rebase). `propose`/`accept` take the proposal out of its slot before
        // they open a bracket, so this never withdraws the proposal in flight.
        self.withdraw_proposal();
        let checkpoint = self.edit_checkpoint();
        self.undo_stack.push(checkpoint);
        if self.undo_stack.len() > MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.in_txn = true;
        // Start accumulating the transaction (OP_LOG.md Increment 2). `ops` is
        // populated by the `op_apply` path (sub-step 2.2); `gen_at_open` lets
        // `commit_txn` detect a zero-write no-op without serializing.
        // A transaction OPENED inside an action's batch takes the action's
        // name, by any bracket (`edit_document`, `with_txn`, or a direct
        // `begin_txn`, row 415). Named at the open so a later explicit
        // `name_txn` still wins.
        self.pending_txn = Some(PendingTxn {
            name: self.batch_action_name.clone(),
            actor: None,
            ops: Vec::new(),
            gen_at_open: self.generation,
            held: false,
            ops_at_preview: None,
            remaps: Vec::new(),
        });
    }

    // --- Pointer gestures (row 526) ---------------------------------------
    //
    // ONE DRAG IS ONE UNDO STEP. A tool's handlers run one pointer event at a
    // time and each batch of effects commits what it opened, so without this a
    // drag that writes as it goes leaves a step per frame, and Escape has no
    // transaction to roll back. A gesture whose handler runs `doc.snapshot`
    // keeps that transaction to its end (workspace/tools/README.md, "A pointer
    // gesture is one transaction").
    //
    // Between two events it is PARKED: `in_txn` is false and the document is
    // the drag so far. Anything else that edits, undoes or saves then finds a
    // settled document: it commits the parked work as a step and goes first
    // (`settle`), and the rest of the drag is a step after it. So a
    // release that never arrives cannot swallow later edits either.

    /// A pointer gesture begins (a press). One still in flight, its release
    /// lost, ends here.
    pub fn begin_gesture(&mut self) {
        self.end_gesture();
        self.gesture = Some(Gesture::default());
    }

    /// The gesture ends (its release has run, or the tool is left): what it did
    /// is one undo step, and none when it changed nothing.
    pub fn end_gesture(&mut self) {
        self.settle_parked();
        self.gesture = None;
    }

    /// Run one event of the gesture in flight, inside its transaction once
    /// `doc.snapshot` has opened one. With no gesture in flight, just `f`.
    pub fn gesture_event<R>(&mut self, f: impl FnOnce(&mut Model) -> R) -> R {
        let outer = self.in_txn;
        let Some(g) = self.gesture.as_mut().filter(|_| !outer) else { return f(self) };
        if g.over {
            // Its handlers still run, for the tool's own state, and what they
            // write is taken back.
            self.begin_txn();
            let r = f(self);
            self.abort_txn();
            return r;
        }
        g.in_event = true;
        let reopens = g.holds && g.parked.is_none();
        if let Some(parked) = g.parked.take() {
            self.pending_txn = Some(parked);
            self.in_txn = true;
        } else if reopens {
            // Something else ended it in the middle of the drag.
            self.snapshot_txn();
        }
        let r = f(self);
        if let Some(g) = self.gesture.as_mut() {
            g.in_event = false;
            if self.in_txn {
                g.parked = self.pending_txn.take();
                self.in_txn = false;
            }
        }
        r
    }

    // --- Typing (row 533) ---------------------------------------------------
    //
    // A typing session is one undo step, and it holds its transaction as a
    // pointer gesture does: parked between two letters. So a command that is
    // not the session's finds a settled document: the text typed so far is a
    // step, the command is the next one, and what is typed after it is another
    // (TYPE_TOOL.md, Other commands while typing).

    /// A session opens on the text at `path`. `open` is its flag, put out here
    /// when a later write leaves nothing to type in ([`Self::watch_typing_across`]).
    pub fn begin_typing(
        &mut self,
        path: std::rc::Rc<std::cell::RefCell<ElementPath>>,
        open: std::rc::Rc<std::cell::Cell<bool>>,
    ) {
        self.begin_gesture();
        self.typing = Some(Typing { path, open });
        self.session_history = Some((false, false));
    }

    /// One change of the text being typed, by the session itself. One that
    /// changes nothing (a Backspace before the first letter) is no edit.
    pub fn write_typing(&mut self, doc: Document) {
        if self.typing.as_ref().is_some_and(|t| {
            let p = t.path.borrow();
            doc.get_element(&p) == self.document.get_element(&p)
        }) {
            return;
        }
        // Another tool's gesture ran between two letters and took the slot, or
        // Undo ended the one that held the letters so far.
        if self.gesture.as_ref().is_none_or(|g| g.over) {
            self.begin_gesture();
        }
        // Its own write closes nothing.
        let typing = self.typing.take();
        self.gesture_event(|m| {
            m.begin_txn();
            m.set_document(doc);
        });
        self.typing = typing;
    }

    /// The session ends: what was typed since the last step is one, and none
    /// when nothing was.
    pub fn end_typing(&mut self) {
        self.end_gesture();
        self.typing = None;
        self.session_history = None;
    }

    /// The effect `doc.snapshot`: open the transaction, and in a gesture's event
    /// hold it to the gesture's end.
    pub fn snapshot_txn(&mut self) {
        self.begin_txn();
        if let Some(g) = self.gesture.as_mut().filter(|g| g.in_event) {
            g.holds = true;
            if let Some(p) = self.pending_txn.as_mut() {
                p.held = true;
            }
        }
    }

    /// Whether the open transaction is a gesture's, and so not the running
    /// batch's to commit.
    pub fn txn_is_held(&self) -> bool {
        self.pending_txn.as_ref().is_some_and(|p| p.held)
    }

    /// The transaction not committed yet: the open one, or a gesture's between
    /// two of its events.
    fn open_txn(&self) -> Option<&PendingTxn> {
        self.pending_txn.as_ref().or_else(|| self.gesture.as_ref()?.parked.as_ref())
    }

    /// Whether it has written.
    fn has_open_edits(&self) -> bool {
        self.open_txn().is_some_and(|p| p.gen_at_open != self.generation)
    }

    /// Commit it: what it has done so far is a step of its own.
    fn settle(&mut self) {
        self.commit_txn();
        self.settle_parked();
    }

    /// Commit what the gesture in flight has done so far.
    fn settle_parked(&mut self) {
        if let Some(parked) = self.gesture.as_mut().and_then(|g| g.parked.take()) {
            self.pending_txn = Some(parked);
            self.in_txn = true;
            self.commit_txn();
        }
    }

    /// Finalize the open transaction: clear the redo stack (the relocated
    /// "new edit invalidates redo" semantics — previously in [`snapshot`]) and
    /// close the bracket. **No-op when no transaction is open**, so a caller that
    /// commits unconditionally at the end of a possibly-no-edit session (e.g. the
    /// type tools, which open the bracket lazily on the first keystroke) does not
    /// spuriously clear redo when nothing was edited.
    pub fn commit_txn(&mut self) {
        if !self.in_txn {
            return;
        }
        self.in_txn = false;
        let pending = self.pending_txn.take();

        // No-op rule (OP_LOG.md §5/§9): a transaction whose net document change
        // is byte-identical is NOT journaled, and its undo checkpoint is dropped
        // so it leaves no undo step (keeping the undo stack and the journal
        // cursor in lock-step). Fast path: if no write happened at all
        // (generation unchanged since the owning begin_txn) it is definitely a
        // no-op; otherwise fall back to the canonical `document_to_test_json`
        // byte-compare against the checkpoint (the same canonicalization the
        // cross-language gate uses).
        //
        // CANONICALLY-INVISIBLE FIELDS (OP_LOG.md §9 Phase P6 follow-up):
        // `document_to_test_json` deliberately OMITS some authoritative fields
        // — notably the Path `stroke_brush` / `stroke_brush_overrides` brush
        // bindings — to keep the cross-language byte-gate compatible with legacy
        // fixtures. That makes the JSON compare BLIND to a transaction whose
        // ONLY net change is a brush edit (e.g. apply_brush_to_selection fired
        // on an already-selected path, where the selection does not change),
        // which would otherwise be dropped here: neither journaled NOR given an
        // undo step. So when the JSON says "no change" we additionally compare
        // the authoritative element trees (`layers` + the `symbols` master
        // store, the only homes of brush-bearing Paths) via `Element`'s derived
        // `PartialEq`, which DOES see those fields. A transaction is a no-op
        // only if BOTH the canonical JSON and the structural compare agree it
        // changed nothing; any canonically-invisible field edit keeps it.
        //
        // The JSON's six decimals hide a change of less than a millionth too, so
        // the artboards, their options, the document setup and the print
        // settings are compared as they are.
        let gen_at_open = pending
            .as_ref()
            .map(|p| p.gen_at_open)
            .unwrap_or(self.generation);
        let no_net_change = self.generation == gen_at_open
            || self.undo_stack.last().is_some_and(|c| {
                document_to_test_json(&c.doc) == document_to_test_json(&self.document)
                    && c.doc.layers == self.document.layers
                    && c.doc.symbols == self.document.symbols
                    && c.doc.artboards == self.document.artboards
                    && c.doc.artboard_options == self.document.artboard_options
                    && c.doc.document_setup == self.document.document_setup
                    && c.doc.print_preferences == self.document.print_preferences
            });
        if no_net_change {
            // Drop the no-op checkpoint; leave redo and the journal untouched.
            self.undo_stack.pop();
            return;
        }

        // A run of nudges is one step (`continue_tip_move`). A gesture is
        // always a step of its own: its frames were one transaction already.
        let held = pending.as_ref().is_some_and(|p| p.held);
        if !held && self.continue_tip_move(pending.as_ref()) {
            return;
        }

        // A real edit invalidates redo on BOTH representations: clear the redo
        // snapshot stack and truncate the journal's redo tail (the relocated
        // "new edit invalidates redo" semantics — OP_LOG.md §5).
        if let (Some(chk), Some(p)) = (self.undo_stack.last_mut(), pending.as_ref()) {
            chk.remaps = p.remaps.clone();
        }
        self.redo_stack.clear();
        // The saved state was among the undone ones: nothing leads back to it,
        // though the count of steps will be the same again.
        if self.saved_journal_head.is_some_and(|saved| saved > self.journal_head) {
            self.saved_journal_head = None;
        }
        self.op_journal.truncate(self.journal_head);
        let parent = self.op_journal.last().map(|t| t.txn_id.clone());
        let txn_actor = pending
            .as_ref()
            .and_then(|p| p.actor.clone())
            .unwrap_or_else(|| Transaction::ACTOR_ARTIST.to_string());
        let txn = Transaction {
            txn_id: format!("txn-{}", self.next_txn_counter),
            name: pending.as_ref().and_then(|p| p.name.clone()),
            ops: pending.map(|p| p.ops).unwrap_or_default(),
            summary: None,
            actor: txn_actor,
            parent,
            lamport: self.next_txn_counter,
            label: None,
        };
        self.next_txn_counter += 1;
        self.op_journal.push(txn);
        self.journal_head = self.op_journal.len();
        self.selected_since_commit = false;
    }

    /// Fold the transaction being committed into the journal's tip when it is
    /// more of the same move (OP_LOG.md §9, "coalescing"): consecutive nudges of
    /// one selection are one undo step (`actions.yaml` `nudge_selection`).
    /// Returns whether it did; the caller then appends nothing.
    ///
    /// It folds only when ALL of these hold:
    ///  * the cursor is at the tip: after an undo the tail is about to be cut;
    ///  * the tip is not what the file holds: the saved step stays as it was
    ///    saved, so that one undo leads back to it;
    ///  * nothing else was selected since the tip was committed. The ops' own
    ///    targets cannot say so: they are ids, and most shapes have none, so two
    ///    shapes' moves both record an empty list (row 526);
    ///  * the transaction is one move, under the tip's name;
    ///  * the move continues the tip's last op ([`continue_move`]).
    ///
    /// The tip keeps its own, earlier checkpoint. A run that comes back to it
    /// exactly is no edit: the tip and its step go too.
    fn continue_tip_move(&mut self, pending: Option<&PendingTxn>) -> bool {
        if self.journal_head != self.op_journal.len() || self.selected_since_commit
            || self.saved_journal_head == Some(self.journal_head) {
            return false;
        }
        let Some(pending) = pending else { return false };
        let [new_op] = pending.ops.as_slice() else { return false };
        let Some(prev) = self.op_journal.last_mut().filter(|t| t.name == pending.name) else {
            return false;
        };
        let Some(prev_op) = prev.ops.last_mut() else { return false };
        if !continue_move(prev_op, new_op) {
            return false;
        }
        let no_distance = ["dx", "dy"].iter()
            .all(|k| prev_op.params.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0) == 0.0);
        self.undo_stack.pop();
        let came_back = no_distance && self.undo_stack.last().is_some_and(|c| {
            document_to_test_json(&c.doc) == document_to_test_json(&self.document)
                && c.doc.layers == self.document.layers
                && c.doc.symbols == self.document.symbols
        });
        if came_back {
            self.op_journal.pop();
            self.journal_head = self.op_journal.len();
            self.undo_stack.pop();
        }
        true
    }

    /// Abandon the open transaction, rolling the document and index back to the
    /// pre-edit checkpoint and discarding it (no redo entry). A `begin_txn`
    /// immediately followed by `abort_txn` is a no-op. No call site uses this in
    /// Increment 1; it exists for Increment 2 (e.g. an AI proposal the artist
    /// rejects after edits were applied through the bracket).
    pub fn abort_txn(&mut self) {
        if self.in_txn {
            let mutated = self.has_open_edits();
            let pending_remaps = self.pending_txn.as_ref().map(|p| p.remaps.clone()).unwrap_or_default();
            if let Some(chk) = self.undo_stack.pop() {
                let old = std::mem::replace(&mut self.document, chk.doc);
                self.id_index = chk.index;
                if mutated {
                    // Rolling back a mutated document changes the visible
                    // document; bump generation just like `undo`/`redo` so
                    // panel memos (e.g. Layers thumbnails) and live caches
                    // do not stay stuck on the aborted preview (row 577).
                    self.generation += 1;
                }
                if pending_remaps.is_empty() {
                    self.watch_across(&old);
                } else {
                    let inv: Vec<_> = pending_remaps.iter().rev().map(|r| r.inverse()).collect();
                    self.apply_focus_remaps_and_watch(&old, &inv);
                }
                // An abort rolls the paste run back with the document: the
                // aborted transaction's paste, if any, never happened.
                self.paste_run = chk.paste_run;
            }
            self.in_txn = false;
            // An aborted transaction was never journaled, so the journal and its
            // cursor are untouched (OP_LOG.md §5).
            self.pending_txn = None;
            // A cancelled gesture holds nothing more: the rest of it is no edit.
            if let Some(g) = self.gesture.as_mut().filter(|g| g.in_event) {
                g.holds = false;
            }
        }
    }

    // --- Agent proposals (docs/AGENT_API.md, OP_LOG.md §8 item 4) ----------

    /// Show `ops` applied as a PREVIEW, journaling nothing. The ops are run once
    /// through a transaction that is then aborted, which both validates them and
    /// yields the previewed document; the pre-proposal document is held in the
    /// proposal. Refused while another proposal is pending, while a transaction
    /// is open, or when any op errors (the document is then unchanged).
    pub fn propose(
        &mut self,
        id: &str,
        actor: &str,
        name: &str,
        ops: &[serde_json::Value],
    ) -> Result<(), ProposalRefusal> {
        if let Some(p) = &self.pending_proposal {
            return Err(ProposalRefusal::AnotherPending(p.id.clone()));
        }
        if self.open_txn().is_some() {
            return Err(ProposalRefusal::TransactionOpen);
        }
        let held = self.document.clone();
        self.begin_txn();
        for op in ops {
            if let Err(e) = crate::document::op_apply::op_apply(self, op) {
                self.abort_txn();
                return Err(ProposalRefusal::OpFailed(format!("{e:?}")));
            }
        }
        let previewed = self.document.clone();
        self.abort_txn();
        self.set_document_unbracketed(previewed, NonUndoableIntent::PreviewReapply);
        self.pending_proposal = Some(Proposal {
            id: id.to_string(),
            actor: actor.to_string(),
            name: name.to_string(),
            ops: ops.to_vec(),
            held,
        });
        Ok(())
    }

    /// Land the pending proposal `id` as ONE transaction named for it and
    /// attributed to its actor: restore the held document, then run the ops
    /// through the ordinary bracket, so the journal replays it like a hand edit.
    pub fn accept_proposal(&mut self, id: &str) -> Result<(), ProposalRefusal> {
        let p = self.take_proposal(id)?;
        self.set_document_unbracketed(p.held, NonUndoableIntent::PreviewReapply);
        self.begin_txn();
        self.name_txn(&p.name);
        if let Some(t) = self.pending_txn.as_mut() {
            t.actor = Some(p.actor.clone());
        }
        for op in &p.ops {
            if let Err(e) = crate::document::op_apply::op_apply(self, op) {
                // The same ops succeeded on the same document at propose time,
                // so this is an invariant break; roll back rather than land half.
                self.abort_txn();
                return Err(ProposalRefusal::OpFailed(format!("{e:?}")));
            }
        }
        self.commit_txn();
        Ok(())
    }

    /// Discard the pending proposal `id`, restoring the held document.
    pub fn reject_proposal(&mut self, id: &str) -> Result<(), ProposalRefusal> {
        let p = self.take_proposal(id)?;
        self.set_document_unbracketed(p.held, NonUndoableIntent::PreviewReapply);
        Ok(())
    }

    /// The id of the pending proposal, if any.
    pub fn pending_proposal_id(&self) -> Option<&str> {
        self.pending_proposal.as_ref().map(|p| p.id.as_str())
    }

    /// The pending proposal's name, which the accept bar shows (Swift:
    /// `pendingProposalName`).
    pub fn pending_proposal_name(&self) -> Option<&str> {
        self.pending_proposal.as_ref().map(|p| p.name.as_str())
    }

    /// The document as it stands without the preview: the held document while
    /// a proposal is pending, else the live one. The journal replays to this
    /// (a preview is not history).
    pub fn document_without_preview(&self) -> &Document {
        self.pending_proposal.as_ref().map_or(&self.document, |p| &p.held)
    }

    fn take_proposal(&mut self, id: &str) -> Result<Proposal, ProposalRefusal> {
        match &self.pending_proposal {
            Some(p) if p.id == id => Ok(self.pending_proposal.take().unwrap()),
            _ => Err(ProposalRefusal::NotPending(id.to_string())),
        }
    }

    /// Withdraw a pending proposal: restore the held document, journaling
    /// nothing. No-op when none is pending.
    fn withdraw_proposal(&mut self) {
        if let Some(p) = self.pending_proposal.take() {
            self.set_document_unbracketed(p.held, NonUndoableIntent::PreviewReapply);
        }
    }

    /// Run `f` inside a transaction: `begin_txn`, then `f(self)` (which performs
    /// the edit via [`set_document`] / Controller methods), then `commit_txn`.
    /// The scoped one-shot form of the bracket — no borrowing guard, so `f` has
    /// full `&mut Model` access. Returns whatever `f` returns.
    ///
    /// Commits only a transaction it opened, matching [`edit_document`] (row
    /// 421): reached while a transaction is already open (an action's
    /// `snapshot`, an outer bracket), it joins that open transaction and leaves
    /// it open for its caller to commit.
    pub fn with_txn<R>(&mut self, f: impl FnOnce(&mut Model) -> R) -> R {
        let opened = !self.in_txn;
        if opened {
            self.begin_txn();
        }
        let r = f(self);
        if opened {
            self.commit_txn();
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::element::*;
    use crate::document::view_glide::View;

    /// A step of the view glides where it may: from what is shown to where the
    /// step leads, the same point under the anchor all the way. Swift's
    /// `aStepOfTheViewGlidesToItsEnd`.
    #[test]
    fn a_step_of_the_view_glides_to_its_end() {
        let (a, b) = (View { zoom: 1.0, x: 10.0, y: 20.0 }, View { zoom: 4.0, x: -290.0, y: -580.0 });
        let mut m = Model::default();
        let step = |m: &mut Model| {
            let shown = m.view();
            m.finish_glide();
            m.show_view(b);
            m.glide_from(shown);
        };
        m.show_view(a);
        step(&mut m);
        assert_eq!((m.view(), m.is_gliding()), (b, false), "no window: at once");

        m.may_glide = true;
        m.show_view(a);
        step(&mut m);
        assert_eq!((m.view(), m.is_gliding()), (a, true), "nothing has moved yet");
        assert!(m.step_glide(5000.0));
        assert_eq!(m.view(), a, "the first frame is the start of its clock");
        // Half the time is seven eighths of the way: 4 to the 7/8.
        assert!(m.step_glide(5080.0));
        let v = m.view();
        assert!((v.zoom - 4f64.powf(0.875)).abs() < 1e-12, "{v:?}");
        // Both views show the point (100, 200) at (110, 220).
        assert!((100.0 * v.zoom + v.x - 110.0).abs() < 1e-9 && (200.0 * v.zoom + v.y - 220.0).abs() < 1e-9, "{v:?}");
        // The next step starts at the goal, and glides from what is shown.
        step(&mut m);
        assert_eq!(m.view(), v);
        m.finish_glide();
        assert_eq!((m.view(), m.is_gliding()), (b, false), "a press: at the end now");
        // The end is exact, and a step that only moves glides too.
        m.show_view(View { x: 0.0, ..b });
        step(&mut m);
        assert!(m.step_glide(0.0) && m.step_glide(80.0));
        assert!((m.view().x + 290.0 * 0.875).abs() < 1e-9 && m.view().zoom == 4.0, "{:?}", m.view());
        assert!(!m.step_glide(161.0) && !m.step_glide(200.0));
        assert_eq!((m.view(), m.is_gliding()), (b, false));
        step(&mut m);
        assert!(!m.is_gliding(), "a step that leads nowhere");
    }

    /// Row 186: Escape exits isolation first, then mask-editing, then nothing.
    #[test]
    fn escape_exits_isolation_first_then_mask_editing() {
        let mut m = Model::default();
        m.mask_isolation_path = Some(vec![0, 1]);
        m.editing_target = EditingTarget::Mask(vec![0, 1]);
        assert!(m.exit_mask_mode_on_escape());
        assert_eq!((m.mask_isolation_path.clone(), m.editing_target.clone()),
                   (None, EditingTarget::Mask(vec![0, 1])), "isolation goes first");
        assert!(m.exit_mask_mode_on_escape());
        assert_eq!(m.editing_target, EditingTarget::Content, "then mask-editing");
        assert!(!m.exit_mask_mode_on_escape(), "then Escape changes nothing");
        assert_eq!((m.mask_isolation_path.clone(), m.editing_target.clone()), (None, EditingTarget::Content));
    }

    fn make_layer(name: &str) -> Element {
        Element::Layer(LayerElem {
            children: Vec::new(),
            isolated_blending: false, knockout_group: false,
            common: CommonProps {
                name: Some(name.to_string()),
                ..Default::default()
            },
            color: None, prints: true,
        })
    }

    #[test]
    fn default_model_has_untitled_filename() {
        let model = Model::default();
        assert!(model.filename.starts_with("Untitled-"));
    }

    #[test]
    fn default_model_has_one_layer() {
        let model = Model::default();
        assert_eq!(model.document().layers.len(), 1);
    }

    #[test]
    fn new_model_with_filename() {
        let model = Model::new(Document::default(), Some("test.svg".to_string()));
        assert_eq!(model.filename, "test.svg");
    }

    #[test]
    fn max_untitled_n_finds_highest() {
        assert_eq!(max_untitled_n(&[]), 0);
        assert_eq!(max_untitled_n(&["drawing.svg".to_string()]), 0);
        assert_eq!(max_untitled_n(&["Untitled-1".to_string()]), 1);
        assert_eq!(
            max_untitled_n(&[
                "Untitled-1".to_string(),
                "Untitled-3".to_string(),
                "logo.svg".to_string(),
            ]),
            3
        );
        // Non-numeric / malformed suffixes are ignored.
        assert_eq!(max_untitled_n(&["Untitled-".to_string(), "Untitled-x".to_string()]), 0);
    }

    #[test]
    fn advance_past_restored_untitled_avoids_collision() {
        // A restored `Untitled-1` must push the next fresh name past it.
        // The counter is a process-global, so other tests may have advanced
        // it further; the invariant is only that the next name never collides
        // with the restored `Untitled-1` (i.e. its N is >= 2).
        advance_next_untitled_past(&["Untitled-1".to_string()]);
        let name = fresh_filename();
        let n: usize = name.strip_prefix("Untitled-").unwrap().parse().unwrap();
        assert!(n >= 2, "expected Untitled-2 or later, got {name}");
    }

    #[test]
    fn set_document() {
        let mut model = Model::default();
        let doc = Document { layers: vec![], selected_layer: 0, selection: vec![], ..Document::default() };
        model.with_txn(|m| m.set_document(doc));
        assert_eq!(model.document().layers.len(), 0);
    }

    #[test]
    fn undo_redo() {
        let mut model = Model::default();
        assert!(!model.can_undo());

        model.begin_txn();
        model.set_document(Document { layers: vec![], selected_layer: 0, selection: vec![], ..Document::default() });
        model.commit_txn();
        assert!(model.can_undo());
        assert!(!model.can_redo());

        model.undo();
        assert_eq!(model.document().layers.len(), 1);
        assert!(model.can_redo());

        model.redo();
        assert_eq!(model.document().layers.len(), 0);
    }

    #[test]
    fn undo_clears_redo_on_new_edit() {
        let mut model = Model::default();
        let layer = make_layer("L1");

        model.begin_txn();
        model.set_document(Document { layers: vec![layer.clone()], selected_layer: 0, selection: vec![], ..Document::default() });
        model.commit_txn();
        model.begin_txn();
        model.set_document(Document { layers: vec![layer.clone(), layer.clone()], selected_layer: 0, selection: vec![], ..Document::default() });
        model.commit_txn();

        model.undo();
        assert_eq!(model.document().layers.len(), 1);
        assert!(model.can_redo());

        model.begin_txn();
        model.set_document(Document { layers: vec![], selected_layer: 0, selection: vec![], ..Document::default() });
        model.commit_txn();
        assert!(!model.can_redo());
    }

    #[test]
    fn undo_empty_stack_is_noop() {
        let mut model = Model::default();
        model.undo();
        assert_eq!(model.document().layers.len(), 1);
    }

    #[test]
    fn redo_empty_stack_is_noop() {
        let mut model = Model::default();
        model.redo();
        assert_eq!(model.document().layers.len(), 1);
    }

    #[test]
    fn undo_stack_capped_at_100() {
        let mut model = Model::default();
        for _ in 0..150 {
            model.snapshot();
        }
        // Internal: undo_stack should not exceed 100
        assert!(model.undo_stack.len() <= 100);
    }

    #[test]
    fn is_modified_default_false() {
        let model = Model::default();
        assert!(!model.is_modified());
    }

    #[test]
    fn is_modified_after_committed_edit() {
        // OP_LOG.md §9: is_modified tracks the journal cursor, so a committed
        // (undoable) transaction marks the document modified.
        let mut model = Model::default();
        model.with_txn(|m| m.set_document(Document::default()));
        assert!(model.is_modified());
    }

    #[test]
    fn is_modified_unbracketed_write_does_not_modify() {
        // OP_LOG.md §9 unified semantics: a non-undoable write (selection /
        // preview / live-drag, via set_document_unbracketed) moves no
        // transaction, so it does NOT mark the document modified. This is the
        // observable flip from the old generation/identity semantics, and the
        // correct behavior — selecting something should not dirty the file.
        // Exercises the real channel (not the test helper) deliberately.
        let mut model = Model::default();
        model.set_document_unbracketed(
            Document {
                layers: vec![make_layer("L")],
                ..Document::default()
            },
            NonUndoableIntent::TestOnly,
        );
        assert!(!model.is_modified());
    }

    #[test]
    fn is_modified_false_after_mark_saved() {
        let mut model = Model::default();
        model.with_txn(|m| m.set_document(Document::default()));
        assert!(model.is_modified());
        model.mark_saved();
        assert!(!model.is_modified());
    }

    fn add_layer(m: &mut Model, name: &str) {
        m.with_txn(|m| {
            let mut doc = m.document().clone();
            doc.layers.push(crate::geometry::element::Element::Layer(crate::geometry::element::LayerElem {
                children: vec![],
                common: crate::geometry::element::CommonProps { name: Some(name.into()), ..Default::default() },
                isolated_blending: false,
                knockout_group: false,
                color: None, prints: true,
            }));
            m.set_document(doc);
        });
    }

    /// Save, undo a step, make another edit: as many steps as when it was
    /// saved, and another drawing. Until 2026-12-30 only the steps were
    /// counted, so it read as saved and closed without a question.
    #[test]
    fn another_edit_after_undoing_the_saved_step_is_modified() {
        let mut m = Model::new(Document::default(), None);
        add_layer(&mut m, "a");
        m.mark_saved();
        m.undo();
        assert!(m.is_modified(), "CONTROL: undone past the saved point");
        add_layer(&mut m, "b");
        assert!(m.is_modified(), "the file holds a, the drawing b");
        m.undo();
        assert!(m.is_modified(), "neither is what is left the file's");
        m.redo();
        assert!(m.is_modified());
        m.mark_saved();
        assert!(!m.is_modified(), "saved again");
    }

    /// An edit that changes nothing cuts nothing off: redo still leads back to
    /// the saved drawing.
    #[test]
    fn an_empty_edit_after_undo_keeps_the_saved_point() {
        let mut m = Model::new(Document::default(), None);
        add_layer(&mut m, "a");
        m.mark_saved();
        m.undo();
        m.with_txn(|_| {});
        assert!(m.is_modified());
        m.redo();
        assert!(!m.is_modified(), "redone to the saved drawing");
    }

    #[test]
    fn mark_unsaved_is_modified_until_saved() {
        let mut m = Model::new(Document::default(), None);
        m.mark_unsaved();
        assert!(m.is_modified(), "with no edit at all");
        add_layer(&mut m, "a");
        m.undo();
        assert!(m.is_modified(), "undo does not lead to a file");
        m.mark_saved();
        assert!(!m.is_modified());
    }

    #[test]
    fn is_modified_false_after_undo_back_to_saved() {
        // OP_LOG.md §9 headline change: with the journal-head cursor, undo back
        // to the saved point reads as NOT modified (the generation/identity
        // semantics reported modified here, because every write — including
        // undo — bumped the generation). This is the 4-way observable flip.
        let mut model = Model::default();
        model.mark_saved(); // saved at journal_head 0
        model.with_txn(|m| {
            m.set_document(Document { layers: vec![], selected_layer: 0, selection: vec![], ..Document::default() });
        });
        assert!(model.is_modified(), "a committed edit is modified");
        model.undo();
        assert!(!model.is_modified(), "undo back to the saved point is not modified");
        model.redo();
        assert!(model.is_modified(), "redo past the saved point is modified again");
    }

    #[test]
    fn center_view_on_artboard_centers_letter_in_default_viewport() {
        // Default Letter artboard is 612x792 at (0, 0). Default
        // viewport is 888x900. At zoom 1.0 the artboard fits
        // (612 ≤ 888, 792 ≤ 900). Pan should center it:
        //   offset_x = 444 - 306 = 138
        //   offset_y = 450 - 396 = 54
        let mut model = Model::default();
        model.center_view_on_current_artboard(&[]);
        assert_eq!(model.zoom_level, 1.0);
        assert_eq!(model.view_offset_x, 138.0);
        assert_eq!(model.view_offset_y, 54.0);
    }

    #[test]
    fn center_view_on_artboard_fits_when_too_large() {
        // Artificially shrink viewport so the default Letter
        // artboard doesn't fit at 1.0. Should fall through to
        // fit_active_artboard semantics.
        let mut model = Model::default();
        model.viewport_w = 400.0;
        model.viewport_h = 400.0;
        model.center_view_on_current_artboard(&[]);
        // zoom is fit-inside with 20px padding:
        // avail = 360, zoom = min(360/612, 360/792) = 0.4545...
        assert!(model.zoom_level < 1.0);
        assert!((model.zoom_level - 360.0/792.0).abs() < 1e-9);
    }

    // ── F7: the two zoom constants the wave did NOT delete ───────────────
    //
    // `center_view_on_current_artboard` survived the 2026-07-27 deletion of the
    // native View verbs still carrying its own `let pad = 20.0` and
    // `.clamp(0.1, 64.0)` — literal copies of `preferences.viewport
    // .fit_padding_px`, `min_zoom` and `max_zoom` — plus `artboards.first()`
    // where the ruling moved everything else to the CURRENT artboard. Parity
    // held only because the literals happen to equal the preference defaults:
    // exactly the "agrees only by coincidence" failure the route tests exist to
    // expose. The three tests below MOVE the preference (or the selection) and
    // require the behaviour to move with it, so a re-hardcoded literal reds.

    /// Seed: Model::default()'s Letter artboard (612x792 at the origin) in a
    /// viewport too small to hold it at 100%, so the FIT branch runs.
    ///   z = (400 - 2*pad) / 792   (height is the binding axis)
    fn fit_branch_model() -> Model {
        let mut model = Model::default();
        model.viewport_w = 400.0;
        model.viewport_h = 400.0;
        model
    }

    #[test]
    fn center_view_fit_branch_follows_the_fit_padding_px_preference() {
        // Guard: with the SHIPPED preference (20) the fit uses 20 — so the
        // assertion below is about the preference being read, not about the
        // formula being different.
        let mut model = fit_branch_model();
        model.center_view_on_current_artboard(&[]);
        assert!((model.zoom_level - 360.0 / 792.0).abs() < 1e-12,
            "shipped fit_padding_px 20: z = {}", model.zoom_level);

        // Now MOVE the preference. A route that reads it lands on 200/792;
        // a route with `let pad = 20.0` lands on 360/792 and reds here.
        let _g = crate::interpreter::effects::ViewportPrefOverride
            ::set("fit_padding_px", 100.0);
        let mut model = fit_branch_model();
        model.center_view_on_current_artboard(&[]);
        assert!((model.zoom_level - 200.0 / 792.0).abs() < 1e-12,
            "fit_padding_px moved to 100: z = {}, want {}",
            model.zoom_level, 200.0 / 792.0);
    }

    #[test]
    fn center_view_fit_branch_follows_the_min_zoom_preference() {
        // Unclamped fit zoom is 360/792 ~= 0.4545. Raise min_zoom above it:
        // a route that reads the preference clamps UP to 1.5; a route with
        // `.clamp(0.1, 64.0)` stays at 0.4545 and reds here.
        let _g = crate::interpreter::effects::ViewportPrefOverride
            ::set("min_zoom", 1.5);
        let mut model = fit_branch_model();
        model.center_view_on_current_artboard(&[]);
        assert_eq!(model.zoom_level, 1.5,
            "min_zoom moved to 1.5: z = {}", model.zoom_level);
    }

    #[test]
    fn center_view_fit_branch_follows_the_max_zoom_preference() {
        // Lower max_zoom below the unclamped fit zoom (0.4545) so the clamp
        // binds from above. `.clamp(0.1, 64.0)` never sees 0.25 and reds.
        let _g = crate::interpreter::effects::ViewportPrefOverride
            ::set("max_zoom", 0.25);
        let mut model = fit_branch_model();
        model.center_view_on_current_artboard(&[]);
        assert_eq!(model.zoom_level, 0.25,
            "max_zoom moved to 0.25: z = {}", model.zoom_level);
    }

    #[test]
    fn center_view_honours_the_panel_selected_current_artboard() {
        // Two boards that fit at 100% in the default 888x900 viewport, at
        // rects that cannot coincide numerically. `ab2` is panel-selected, so
        // `artboards.first()` lands on a measurably different pan.
        let mut model = Model::default();
        let mut ab1 = crate::document::artboard::Artboard
            ::default_with_id("ab1".to_string());
        ab1.width = 612.0;
        ab1.height = 792.0;
        let mut ab2 = crate::document::artboard::Artboard
            ::default_with_id("ab2".to_string());
        ab2.x = 200.0;
        ab2.y = 150.0;
        ab2.width = 100.0;
        ab2.height = 50.0;
        let mut doc = model.document().clone();
        doc.artboards = vec![ab1, ab2];
        model.set_document_for_test(doc);

        model.center_view_on_current_artboard(&["ab2".to_string()]);
        assert_eq!(model.zoom_level, 1.0);
        // ab2 centre (250, 175) at 888x900 → (444 - 250, 450 - 175).
        assert_eq!(model.view_offset_x, 194.0,
            "panel-selected ab2 must be centred, not artboards.first()");
        assert_eq!(model.view_offset_y, 275.0);

        // …and the first board is genuinely a different answer, so the
        // assertion above is discriminating rather than accidentally satisfied.
        let mut model = Model::default();
        let mut ab1 = crate::document::artboard::Artboard
            ::default_with_id("ab1".to_string());
        ab1.width = 612.0;
        ab1.height = 792.0;
        let mut ab2 = crate::document::artboard::Artboard
            ::default_with_id("ab2".to_string());
        ab2.x = 200.0;
        ab2.y = 150.0;
        ab2.width = 100.0;
        ab2.height = 50.0;
        let mut doc = model.document().clone();
        doc.artboards = vec![ab1, ab2];
        model.set_document_for_test(doc);
        model.center_view_on_current_artboard(&[]);
        assert_eq!(model.view_offset_x, 138.0, "no selection → the first board");
        assert_eq!(model.view_offset_y, 54.0);
    }

    #[test]
    fn center_view_on_artboard_skips_with_zero_viewport() {
        let mut model = Model::default();
        model.viewport_w = 0.0;
        model.viewport_h = 0.0;
        model.zoom_level = 2.0;
        model.view_offset_x = 100.0;
        model.view_offset_y = 50.0;
        model.center_view_on_current_artboard(&[]);
        // No-op: pre-existing values preserved.
        assert_eq!(model.zoom_level, 2.0);
        assert_eq!(model.view_offset_x, 100.0);
        assert_eq!(model.view_offset_y, 50.0);
    }

    // ── Phase 4b: id->element index companion ───────────────────────────

    fn id_rect(id: &str) -> Element {
        Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: None,
            common: CommonProps { id: Some(id.to_string()), ..Default::default() },
            fill_gradient: None, stroke_gradient: None,
        })
    }

    #[test]
    fn id_index_paired_with_document_at_construction() {
        // Default + new() build the index up front so paint can read it.
        let model = Model::default();
        assert_eq!(model.id_index(), &rebuild_id_index(model.document()));
        let model2 = Model::new(Document::default(), None);
        assert_eq!(model2.id_index(), &rebuild_id_index(model2.document()));
    }

    #[test]
    fn id_index_tracks_set_document() {
        let mut model = Model::default();
        // set_document refreshes the index incrementally.
        let mut doc = model.document().clone();
        doc.layers[0].children_mut().unwrap().push(std::rc::Rc::new(id_rect("a")));
        model.set_document_for_test(doc);
        assert!(model.id_index().get("a").is_some());
        assert_eq!(model.id_index(), &rebuild_id_index(model.document()));

        // A second clone -> mutate -> set_document keeps the index consistent.
        let mut doc = model.document().clone();
        doc.layers[0].children_mut().unwrap().push(std::rc::Rc::new(id_rect("b")));
        model.set_document_for_test(doc);
        assert!(model.id_index().get("b").is_some());
        assert_eq!(model.id_index(), &rebuild_id_index(model.document()));
    }

    #[test]
    fn id_index_matches_rebuild_after_controller_edits_and_undo_and_resolves() {
        use crate::document::controller::Controller;
        use crate::geometry::live::{
            ElementResolver, ElementRef, ReferenceElem, VisitSet,
        };

        // A resolver that reads the Model's persistent index, so the test
        // exercises the same map paint installs (not a fresh rebuild).
        struct ModelResolver<'a>(&'a IdIndex);
        impl ElementResolver for ModelResolver<'_> {
            fn resolve(&self, id: &ElementRef) -> Option<std::rc::Rc<Element>> {
                self.0.get(&id.0).cloned()
            }
        }

        let mut model = Model::default();

        // Edit 1: add an id-bearing rect "r1" (undoable).
        model.snapshot();
        Controller::add_element(&mut model, id_rect("r1"));
        // Edit 2: add a second id-bearing rect "r2" (undoable).
        model.snapshot();
        Controller::add_element(&mut model, id_rect("r2"));
        // Both ids present, index consistent with the document.
        assert!(model.id_index().get("r1").is_some());
        assert!(model.id_index().get("r2").is_some());
        assert_eq!(model.id_index(), &rebuild_id_index(model.document()));

        // Undo edit 2: the carried (paired) index must equal a from-scratch
        // rebuild of the restored document — this is the gate, asserted
        // explicitly (it also fires as a debug_assert inside undo()).
        model.undo();
        assert_eq!(
            model.id_index(), &rebuild_id_index(model.document()),
            "after undo the carried index equals rebuild(document)",
        );
        assert!(model.id_index().get("r1").is_some(), "r1 survives the undo");
        assert!(model.id_index().get("r2").is_none(), "r2 removed by undo");

        // The index resolves a live reference to the surviving target.
        let resolver = ModelResolver(model.id_index());
        let reference = ReferenceElem::new(ElementRef("r1".into()), CommonProps::default());
        let mut visiting = VisitSet::new();
        let ps = reference.evaluate_with(&resolver, &mut visiting).anchors();
        assert_eq!(ps.len(), 1, "reference to r1 resolves to its single ring");

        // Redo edit 2: index again carries r2 and matches rebuild.
        model.redo();
        assert!(model.id_index().get("r2").is_some(), "redo restores r2");
        assert_eq!(model.id_index(), &rebuild_id_index(model.document()));
    }

    // ── Phase 4b: incremental index maintenance wiring ──────────────────
    //
    // The Model now maintains `id_index` incrementally (O(changed)) at the
    // single set_document chokepoint instead of full rebuilds. Each
    // test asserts `id_index() == rebuild_id_index(document())` explicitly
    // after the edit (beyond the always-on debug_assert gate) and that an
    // affected reference still resolves.

    // Resolver reading the Model's persistent index, shared by the tests.
    struct IxResolver<'a>(&'a IdIndex);
    impl crate::geometry::live::ElementResolver for IxResolver<'_> {
        fn resolve(
            &self,
            id: &crate::geometry::live::ElementRef,
        ) -> Option<std::rc::Rc<Element>> {
            self.0.get(&id.0).cloned()
        }
    }

    fn resolves(model: &Model, id: &str) -> bool {
        use crate::geometry::live::{
            ReferenceElem, ElementRef, VisitSet,
        };
        let resolver = IxResolver(model.id_index());
        let reference = ReferenceElem::new(ElementRef(id.into()), CommonProps::default());
        let mut visiting = VisitSet::new();
        !reference
            .evaluate_with(&resolver, &mut visiting)
            .is_empty()
    }

    #[test]
    fn incremental_set_document_leaf_insert_matches_rebuild() {
        let mut model = Model::default();
        let mut doc = model.document().clone();
        doc.layers[0].children_mut().unwrap().push(std::rc::Rc::new(id_rect("ins")));
        model.set_document_for_test(doc);
        assert_eq!(model.id_index(), &rebuild_id_index(model.document()));
        assert!(resolves(&model, "ins"), "inserted target resolves");
    }

    #[test]
    fn incremental_insert_then_delete_matches_rebuild() {
        let mut model = Model::default();
        let mut doc = model.document().clone();
        doc.layers[0].children_mut().unwrap().push(std::rc::Rc::new(id_rect("gm")));
        model.set_document_for_test(doc);
        assert_eq!(model.id_index(), &rebuild_id_index(model.document()));
        assert!(resolves(&model, "gm"));
        // A second edit (delete) through set_document also stays consistent.
        let mut doc = model.document().clone();
        doc.layers[0].children_mut().unwrap().clear();
        model.set_document_for_test(doc);
        assert_eq!(model.id_index(), &rebuild_id_index(model.document()));
        assert!(!resolves(&model, "gm"), "deleted target no longer resolves");
    }

    #[test]
    fn incremental_subtree_replace_matches_rebuild() {
        let mut model = Model::default();
        // Seed a group with two ided descendants.
        let mut doc = model.document().clone();
        let g = Element::Group(GroupElem {
            children: vec![
                std::rc::Rc::new(id_rect("a")),
                std::rc::Rc::new(id_rect("b")),
            ],
            isolated_blending: false, knockout_group: false,
            common: CommonProps { id: Some("g".into()), ..Default::default() },
        });
        doc.layers[0].children_mut().unwrap().push(std::rc::Rc::new(g));
        model.set_document_for_test(doc);
        assert_eq!(model.id_index(), &rebuild_id_index(model.document()));

        // Replace the group wholesale via a CoW edit.
        let mut doc2 = model.document().clone();
        let g2 = Element::Group(GroupElem {
            children: vec![std::rc::Rc::new(id_rect("c"))],
            isolated_blending: false, knockout_group: false,
            common: CommonProps { id: Some("g2".into()), ..Default::default() },
        });
        doc2.layers[0].children_mut().unwrap()[0] = std::rc::Rc::new(g2);
        model.set_document_for_test(doc2);
        assert_eq!(model.id_index(), &rebuild_id_index(model.document()));
        assert!(resolves(&model, "c"));
        assert!(!resolves(&model, "a") && !resolves(&model, "b"), "old subtree gone");
    }

    /// Row 466: three rects in layer 0, all selected, with the middle rect
    /// `[0, 1]` watched as the Align key object.
    fn key_watch_model() -> Model {
        use crate::document::document::ElementSelection;
        let mut model = Model::default();
        let mut doc = model.document().clone();
        for id in ["k0", "k1", "k2"] {
            doc.layers[0].children_mut().unwrap().push(std::rc::Rc::new(id_rect(id)));
        }
        doc.selection = vec![
            ElementSelection::all(vec![0, 0]),
            ElementSelection::all(vec![0, 1]),
            ElementSelection::all(vec![0, 2]),
        ];
        model.set_document_for_test(doc);
        model.set_key_watch(Some(KeyWatch { path: vec![0, 1], dropped: false }));
        model
    }

    /// A clone of `model`'s document with `paths` selected.
    fn selecting(model: &Model, paths: &[ElementPath]) -> Document {
        use crate::document::document::ElementSelection;
        let mut doc = model.document().clone();
        doc.selection = paths.iter().cloned().map(ElementSelection::all).collect();
        doc
    }

    /// Whether `model`'s Align key watch has been marked dropped.
    fn key_dropped(model: &Model) -> bool {
        model.key_watch().is_some_and(|w| w.dropped)
    }

    /// ALIGN.md §Panel state (row 466): a document write that leaves the
    /// watched key out of the selection marks it dropped, and re-selecting it
    /// later does not clear the dropped flag (Hide -> Show All -> Select All).
    #[test]
    fn a_write_that_deselects_the_watched_key_drops_it_for_good() {
        let mut m = key_watch_model();
        m.edit_document(selecting(&m, &[vec![0, 0], vec![0, 2]]));
        assert!(key_dropped(&m), "deselecting the key marks it dropped");
        m.edit_document(selecting(&m, &[vec![0, 0], vec![0, 1], vec![0, 2]]));
        assert!(key_dropped(&m), "re-selecting the key does not restore a dropped watch");
    }

    /// ALIGN.md §Panel state (row 466): a selection change that still includes
    /// the key path with the same element keeps the watched key alive.
    #[test]
    fn a_selection_change_that_keeps_the_key_and_its_element_keeps_it() {
        let mut m = key_watch_model();
        m.edit_document(selecting(&m, &[vec![0, 1]]));
        assert!(!key_dropped(&m), "keeping the same element selected keeps the key");
    }

    /// ALIGN.md §Panel state (row 466): the key is an element, not a path.
    /// Replacing the element at the key's path while the selection changes
    /// (Group's shape) drops the watch even though the path stays selected.
    #[test]
    fn another_element_at_the_key_path_drops_it_when_the_selection_changes() {
        let mut m = key_watch_model();
        let mut doc = selecting(&m, &[vec![0, 1]]);
        doc.layers[0].children_mut().unwrap()[1] = std::rc::Rc::new(id_rect("group"));
        m.edit_document(doc);
        assert!(key_dropped(&m), "a different element at the key path drops the watch");
    }

    /// ALIGN.md §Panel state (row 466): a document edit that leaves the
    /// selection unchanged (a nudge or property edit on the key) keeps the
    /// watched key alive even though the element value changed.
    #[test]
    fn an_edit_that_leaves_the_selection_alone_keeps_the_key() {
        let mut m = key_watch_model();
        let mut doc = m.document().clone();
        doc.layers[0].children_mut().unwrap()[1] = std::rc::Rc::new(id_rect("moved"));
        m.edit_document(doc);
        assert!(!key_dropped(&m), "unchanged selection keeps the watched key");
    }

    /// ALIGN.md §Panel state (row 466): `undo`, `redo` and `abort_txn` each
    /// write `self.document` outside `write_document`, so each must run the
    /// key watch law when it changes the selection and drops the key.
    #[test]
    fn undo_redo_and_abort_drop_a_key_they_deselect() {
        let mut m = key_watch_model();
        m.edit_document(selecting(&m, &[vec![0, 0]]));
        m.edit_document(selecting(&m, &[vec![0, 0], vec![0, 1]]));

        m.set_key_watch(Some(KeyWatch { path: vec![0, 1], dropped: false }));
        m.undo();
        assert!(key_dropped(&m), "undo that deselects the key drops it");

        m.undo();
        m.set_key_watch(Some(KeyWatch { path: vec![0, 1], dropped: false }));
        m.redo();
        assert!(key_dropped(&m), "redo that deselects the key drops it");

        m.set_key_watch(Some(KeyWatch { path: vec![0, 1], dropped: false }));
        m.begin_txn();
        m.set_document(selecting(&m, &[vec![0, 1]]));
        assert!(!key_dropped(&m), "selecting the key inside a txn keeps it");
        m.abort_txn();
        assert!(key_dropped(&m), "abort_txn rolling back to a selection without the key drops it");
    }

    #[test]
    fn incremental_delete_selection_multi_matches_rebuild() {
        use crate::document::document::ElementSelection;
        let mut model = Model::default();
        let mut doc = model.document().clone();
        for id in ["d1", "d2", "d3"] {
            doc.layers[0].children_mut().unwrap().push(std::rc::Rc::new(id_rect(id)));
        }
        model.set_document_for_test(doc);
        assert_eq!(model.id_index(), &rebuild_id_index(model.document()));

        // Select d1 and d3 (paths [0,0] and [0,2]) and delete them together.
        let mut doc2 = model.document().clone();
        doc2.selection = vec![
            ElementSelection::all(vec![0, 0]),
            ElementSelection::all(vec![0, 2]),
        ];
        let after = doc2.delete_selection();
        model.set_document_for_test(after);
        assert_eq!(model.id_index(), &rebuild_id_index(model.document()));
        assert!(!resolves(&model, "d1") && !resolves(&model, "d3"), "both deleted");
        assert!(resolves(&model, "d2"), "untouched sibling survives");
    }

    #[test]
    fn incremental_make_and_delete_symbol_matches_rebuild() {
        use crate::document::controller::Controller;
        let mut model = Model::default();
        // Place an ided rect, then promote it to a master.
        let mut doc = model.document().clone();
        doc.layers[0].children_mut().unwrap().push(std::rc::Rc::new(id_rect("sym")));
        model.set_document_for_test(doc);

        Controller::make_symbol(&mut model, &vec![0, 0], "sym", "inst1");
        assert_eq!(
            model.id_index(), &rebuild_id_index(model.document()),
            "make_symbol leaves index consistent",
        );
        assert!(resolves(&model, "sym"), "master resolves from doc.symbols");

        Controller::delete_symbol(&mut model, "sym");
        assert_eq!(
            model.id_index(), &rebuild_id_index(model.document()),
            "delete_symbol leaves index consistent",
        );
        assert!(!resolves(&model, "sym"), "deleted master no longer resolves");
    }

    #[test]
    fn incremental_undo_redo_matches_rebuild_and_resolves() {
        let mut model = Model::default();
        model.begin_txn();
        let mut doc = model.document().clone();
        doc.layers[0].children_mut().unwrap().push(std::rc::Rc::new(id_rect("u1")));
        model.set_document_for_test(doc);
        model.commit_txn();
        assert_eq!(model.id_index(), &rebuild_id_index(model.document()));
        assert!(resolves(&model, "u1"));

        model.undo();
        assert_eq!(model.id_index(), &rebuild_id_index(model.document()));
        assert!(!resolves(&model, "u1"), "undo removes the target");

        model.redo();
        assert_eq!(model.id_index(), &rebuild_id_index(model.document()));
        assert!(resolves(&model, "u1"), "redo restores the target");
    }

    #[test]
    fn restore_preview_snapshot_funnels_through_write_document() {
        // Funneling invariant (Arc 1 S1): restore_preview_snapshot routes
        // through the single non-history-nav write funnel. Capture, mutate,
        // restore -> the generation bumped, the carried index equals a fresh
        // rebuild, and the document byte-equals the captured snapshot.
        let mut model = Model::default();
        model.capture_preview_snapshot();
        let snap_json = document_to_test_json(model.document());
        let snap_layers = model.document().layers.clone();
        let snap_symbols = model.document().symbols.clone();

        let mut doc = model.document().clone();
        doc.layers[0].children_mut().unwrap().push(std::rc::Rc::new(id_rect("pvf")));
        model.set_document_for_test(doc);
        let gen_before_restore = model.generation();

        model.restore_preview_snapshot();
        assert!(model.generation() > gen_before_restore, "restore bumps the generation");
        assert_eq!(
            model.id_index(), &rebuild_id_index(model.document()),
            "carried index equals a fresh rebuild after restore",
        );
        assert_eq!(
            document_to_test_json(model.document()), snap_json,
            "restored document byte-equals the captured snapshot",
        );
        assert_eq!(model.document().layers, snap_layers);
        assert_eq!(model.document().symbols, snap_symbols);
    }

    #[test]
    fn incremental_restore_preview_snapshot_matches_rebuild() {
        let mut model = Model::default();
        // Capture a baseline, edit, then restore the snapshot.
        model.capture_preview_snapshot();
        let mut doc = model.document().clone();
        doc.layers[0].children_mut().unwrap().push(std::rc::Rc::new(id_rect("pv")));
        model.set_document_for_test(doc);
        assert!(resolves(&model, "pv"));

        model.restore_preview_snapshot();
        assert_eq!(model.id_index(), &rebuild_id_index(model.document()));
        assert!(!resolves(&model, "pv"), "preview edit reverted");
    }

    // --- Transaction bracket (OP_LOG.md Increment 1, sub-step 1) ----------
    //
    // These pin the new begin_txn/commit_txn/abort_txn/with_txn primitives.
    // The bracket is byte-equivalent to the old snapshot()+set_document path
    // except the redo-clear is relocated to commit_txn (not begin) — verified
    // explicitly below.

    fn empty_doc() -> Document {
        Document { layers: vec![], selected_layer: 0, selection: vec![], ..Document::default() }
    }

    #[test]
    #[should_panic(expected = "set_document outside a transaction")]
    fn set_document_outside_txn_panics() {
        // The enforced chokepoint (OP_LOG.md Increment 1): an undoable write that
        // skipped the transaction bracket fails the test suite via the live
        // debug_assert!(in_txn) in set_document. Non-undoable writes that need no
        // bracket use set_document_unbracketed (no assert) instead.
        let mut model = Model::default();
        model.set_document(empty_doc()); // no begin_txn -> debug_assert fires
    }

    #[test]
    fn begin_txn_captures_pre_edit_doc_for_undo() {
        // begin_txn pushes the PRE-edit checkpoint; after a set_document edit and
        // commit, undo restores the document as it was before begin_txn.
        let mut model = Model::default();
        assert_eq!(model.document().layers.len(), 1); // pre-edit state

        model.begin_txn();
        assert!(model.in_txn);
        model.set_document(empty_doc()); // the edit
        model.commit_txn();
        assert!(!model.in_txn);
        assert_eq!(model.document().layers.len(), 0);

        model.undo();
        assert_eq!(model.document().layers.len(), 1, "undo restored the pre-begin_txn document");
        assert_eq!(model.id_index(), &rebuild_id_index(model.document()));
    }

    #[test]
    fn redo_clears_at_commit_not_begin() {
        // The redo-clear moved from snapshot() into commit_txn(). So after an
        // undo (redo non-empty), begin_txn must LEAVE redo intact and only
        // commit_txn clears it.
        let mut model = Model::default();
        model.begin_txn();
        model.set_document(empty_doc());
        model.commit_txn();
        model.undo();
        assert!(model.can_redo(), "undo populates redo");

        model.begin_txn();
        assert!(model.can_redo(), "begin_txn does NOT clear redo");
        model.set_document(empty_doc());
        model.commit_txn();
        assert!(!model.can_redo(), "commit_txn clears redo (new edit invalidates redo)");
    }

    #[test]
    fn begin_txn_is_idempotent_while_open() {
        // A session that calls begin_txn repeatedly pushes exactly ONE checkpoint
        // and undoes in one step (the type-tool lazy-session shape).
        let mut model = Model::default();
        let before = model.undo_stack.len();
        model.begin_txn();
        model.set_document(empty_doc());
        model.begin_txn(); // nested / repeated — no-op while open
        model.set_document(Document { layers: vec![make_layer("L")], ..Document::default() });
        model.commit_txn();
        assert_eq!(model.undo_stack.len(), before + 1, "exactly one checkpoint for the session");

        model.undo();
        assert_eq!(model.document().layers.len(), 1, "one undo step reverts the whole session");
    }

    #[test]
    fn abort_txn_rolls_back_edits() {
        let mut model = Model::default();
        let undo_before = model.undo_stack.len();

        model.begin_txn();
        model.set_document(empty_doc()); // edit
        let gen_after_edit = model.generation();
        model.abort_txn();

        assert!(!model.in_txn);
        assert!(model.generation() > gen_after_edit, "abort rolling back an edit bumps generation");
        assert_eq!(model.document().layers.len(), 1, "abort restored the pre-edit document");
        assert_eq!(model.undo_stack.len(), undo_before, "abort discarded the checkpoint");
        assert_eq!(model.id_index(), &rebuild_id_index(model.document()));
    }

    #[test]
    fn begin_then_abort_with_no_edit_is_noop() {
        let mut model = Model::default();
        let gen_before = model.generation();
        let undo_before = model.undo_stack.len();

        model.begin_txn();
        model.abort_txn();

        assert!(!model.in_txn);
        assert_eq!(model.generation(), gen_before, "no generation churn");
        assert_eq!(model.undo_stack.len(), undo_before);
        assert_eq!(model.document().layers.len(), 1);
    }

    #[test]
    fn with_txn_brackets_one_undo_step() {
        let mut model = Model::default();
        model.with_txn(|m| {
            m.set_document(empty_doc());
            m.set_document(Document { layers: vec![make_layer("A"), make_layer("B")], ..Document::default() });
        });
        assert!(!model.in_txn);
        assert_eq!(model.document().layers.len(), 2);

        model.undo();
        assert_eq!(model.document().layers.len(), 1, "the whole with_txn body is one undo step");
    }

    // Row 421: `with_txn` reached while a transaction is ALREADY open (an
    // action's `snapshot`, an outer bracket) joins it and leaves it open, as
    // `edit_document` does (`let opened = !self.in_txn`). Mirrors Swift's
    // `modelWithTxnInsideAnOpenTransactionJoinsItAndLeavesItOpen`.
    #[test]
    fn with_txn_inside_open_txn_joins_it_and_leaves_it_open() {
        let mut model = Model::default();
        let start = model.document().clone();
        let a = Document { layers: vec![make_layer("A")], ..Document::default() };
        let ab = Document { layers: vec![make_layer("A"), make_layer("B")], ..Document::default() };

        model.begin_txn();
        model.with_txn(|m| m.set_document(a));
        assert!(model.in_txn, "the inner with_txn must leave its caller's transaction open");
        model.edit_document(ab.clone());
        model.commit_txn();

        assert_eq!(model.journal().len(), 1, "one outer bracket = one journal entry");
        assert_eq!(model.document().layers, ab.layers);
        model.undo();
        assert_eq!(model.document().layers, start.layers, "one undo returns to before the outer bracket");
        assert!(!model.can_undo(), "one outer bracket = one undo step");
    }

    #[test]
    fn set_document_unbracketed_matches_set_document() {
        // Behavior-identical in this sub-step: same resulting document, same
        // generation bump, index stays consistent — but no checkpoint is pushed
        // (it is the non-undoable channel).
        let mut a = Model::default();
        let mut b = Model::default();
        let g_a = a.generation();
        let g_b = b.generation();

        a.with_txn(|m| m.set_document(empty_doc()));
        // Exercises the real channel (not the test helper) deliberately.
        b.set_document_unbracketed(empty_doc(), NonUndoableIntent::TestOnly);

        assert_eq!(a.document().layers.len(), b.document().layers.len());
        assert_eq!(a.generation() - g_a, b.generation() - g_b, "both bump generation by one");
        assert_eq!(b.id_index(), &rebuild_id_index(b.document()));
        assert!(!b.can_undo(), "unbracketed write pushes no checkpoint");
        assert!(a.can_undo(), "bracketed write pushes a checkpoint");
    }

    #[test]
    fn unbracketed_write_never_journals_and_never_advances_the_cursor() {
        // Rust mirror of Swift's `setDocumentUnbracketedNeverAsserts` pin
        // (WriteChokepointTests.swift): an unbracketed write never journals,
        // never advances journal_head, and leaves undo unavailable — the
        // property that lets the live guard tell "deliberately not undoable"
        // from "forgot a transaction".
        let mut model = Model::default();
        let head = model.journal_head();
        let len = model.journal().len();
        model.set_document_unbracketed(empty_doc(), NonUndoableIntent::TestOnly);
        assert_eq!(model.document().layers.len(), 0, "the write landed");
        assert_eq!(model.journal().len(), len, "never journals");
        assert_eq!(model.journal_head(), head, "never advances journal_head");
        assert!(!model.can_undo(), "leaves undo unavailable");
        assert!(!model.is_modified(), "moves no transaction, so not modified");
    }

    #[test]
    fn selection_intent_allows_a_selection_only_write() {
        use crate::document::document::ElementSelection;
        let mut model = Model::default();
        let mut doc = model.document().clone();
        doc.selection = vec![ElementSelection::all(vec![0])];
        model.set_document_unbracketed(doc, NonUndoableIntent::Selection);
        assert_eq!(model.document().selection.len(), 1);
        assert!(!model.can_undo());
    }

    #[test]
    #[should_panic(expected = "outside selection state")]
    fn selection_intent_with_content_change_panics() {
        // The Selection teeth (Arc 1 S1): a Selection-intent write that also
        // changes document content trips the debug-only validation, so a
        // misclassified call site fails the suite instead of silently hiding
        // an unjournaled content edit behind the selection channel.
        let mut model = Model::default();
        let mut doc = model.document().clone();
        doc.layers[0].children_mut().unwrap().push(std::rc::Rc::new(id_rect("sneak")));
        model.set_document_unbracketed(doc, NonUndoableIntent::Selection);
    }

    // --- Transaction journal (OP_LOG.md Increment 2, sub-step 2.1) ---------
    //
    // These pin the journal as a cursor: commit appends one Transaction per
    // net-change transaction, undo/redo move the cursor, the redo tail is
    // dropped on a new commit, no-op transactions are not journaled, and the
    // txn ids are a deterministic counter. The ops list is populated in a later
    // sub-step; here the journal's transaction COUNT + cursor are what matter.

    #[test]
    fn commit_journals_one_transaction_per_net_change_edit() {
        let mut model = Model::default();
        assert_eq!(model.journal().len(), 0);
        assert_eq!(model.journal_head(), 0);

        model.with_txn(|m| m.set_document(empty_doc()));
        assert_eq!(model.journal().len(), 1, "one committed edit = one transaction");
        assert_eq!(model.journal_head(), 1, "cursor advanced to the new transaction");

        model.with_txn(|m| m.set_document(Document { layers: vec![make_layer("A")], ..Document::default() }));
        assert_eq!(model.journal().len(), 2);
        assert_eq!(model.journal_head(), 2);
    }

    #[test]
    fn txn_ids_are_a_deterministic_counter() {
        // OP_LOG.md §7: txn-0, txn-1, … so the journal file is byte-shareable.
        let mut model = Model::default();
        model.with_txn(|m| m.set_document(empty_doc()));
        model.with_txn(|m| m.set_document(Document { layers: vec![make_layer("A")], ..Document::default() }));
        assert_eq!(model.journal()[0].txn_id, "txn-0");
        assert_eq!(model.journal()[1].txn_id, "txn-1");
        // The causal parent edge points at the prior transaction.
        assert_eq!(model.journal()[0].parent, None);
        assert_eq!(model.journal()[1].parent.as_deref(), Some("txn-0"));
    }

    #[test]
    fn no_op_transaction_is_not_journaled_and_leaves_no_undo_step() {
        // OP_LOG.md §5/§9: an empty / zero-net-change transaction is elided from
        // BOTH the journal and the undo stack.
        let mut model = Model::default();
        model.with_txn(|_m| { /* no edit */ });
        assert_eq!(model.journal().len(), 0, "no-op is not journaled");
        assert_eq!(model.journal_head(), 0);
        assert!(!model.can_undo(), "no-op leaves no undo step");

        // A write that nets back to the checkpoint document is also a no-op
        // (compared via document_to_test_json — the canonical byte form).
        let checkpoint = model.document().clone();
        model.with_txn(|m| {
            m.set_document(empty_doc());
            m.set_document(checkpoint.clone()); // back to the exact checkpoint
        });
        assert_eq!(model.journal().len(), 0, "net-identical transaction is not journaled");
        assert!(!model.can_undo());
        assert!(!model.is_modified());
    }

    /// A change too small for the six decimals of the test JSON is a change all
    /// the same: it is a step, and the document has to be saved.
    #[test]
    fn a_tiny_change_of_the_page_is_a_change() {
        type Edit = fn(&mut Document);
        let edits: [(&str, Edit); 4] = [
            ("an artboard", |d| d.artboards[0].x += 1e-7),
            ("the artboard options", |d| d.artboard_options.update_while_dragging = !d.artboard_options.update_while_dragging),
            ("the document setup", |d| d.document_setup.bleed_top += 1e-7),
            ("the print settings", |d| d.print_preferences.media_width += 1e-7),
        ];
        for (what, edit) in edits {
            let mut model = Model::default();
            model.with_txn(|m| { let mut d = m.document().clone(); edit(&mut d); m.set_document(d); });
            assert!(model.can_undo() && model.is_modified(), "{what}");
        }
    }

    #[test]
    fn undo_and_redo_move_the_journal_cursor() {
        let mut model = Model::default();
        model.with_txn(|m| m.set_document(empty_doc()));
        model.with_txn(|m| m.set_document(Document { layers: vec![make_layer("A")], ..Document::default() }));
        assert_eq!(model.journal_head(), 2);

        model.undo();
        assert_eq!(model.journal_head(), 1, "undo moves the cursor back");
        model.undo();
        assert_eq!(model.journal_head(), 0);
        // The journal itself is retained across undo (it is a cursor, not a high-water mark).
        assert_eq!(model.journal().len(), 2);

        model.redo();
        assert_eq!(model.journal_head(), 1, "redo moves the cursor forward");
        model.redo();
        assert_eq!(model.journal_head(), 2);
    }

    #[test]
    fn new_commit_after_undo_drops_the_redo_tail_of_the_journal() {
        // OP_LOG.md §5: commit truncates the journal at journal_head and appends,
        // so a new edit after undo drops the undone (redo) transactions.
        let mut model = Model::default();
        model.with_txn(|m| m.set_document(empty_doc()));                       // txn-0
        model.with_txn(|m| m.set_document(Document { layers: vec![make_layer("A")], ..Document::default() })); // txn-1
        assert_eq!(model.journal().len(), 2);

        model.undo(); // cursor at 1, txn-1 is now the redo tail
        assert_eq!(model.journal_head(), 1);

        model.with_txn(|m| m.set_document(Document { layers: vec![make_layer("B")], ..Document::default() })); // new txn
        assert_eq!(model.journal().len(), 2, "redo tail dropped, new txn appended");
        assert_eq!(model.journal_head(), 2);
        assert_eq!(model.journal()[1].txn_id, "txn-2", "counter keeps advancing");
        assert!(!model.can_redo(), "redo cleared on the new edit");
    }

    #[test]
    fn abort_does_not_journal_or_move_the_cursor() {
        let mut model = Model::default();
        model.with_txn(|m| m.set_document(empty_doc())); // txn-0
        let head = model.journal_head();
        let len = model.journal().len();

        model.begin_txn();
        model.set_document(Document { layers: vec![make_layer("Z")], ..Document::default() });
        model.abort_txn();

        assert_eq!(model.journal().len(), len, "aborted transaction is not journaled");
        assert_eq!(model.journal_head(), head, "cursor unmoved by abort");
        assert_eq!(model.document().layers.len(), 0, "abort rolled back the edit");
    }

    // --- Versioning labels (OP_LOG.md Increment 3a) -----------------------

    #[test]
    fn label_version_stores_a_version_and_stamps_the_transaction() {
        let mut model = Model::default();
        model.with_txn(|m| m.set_document(Document { layers: vec![make_layer("A")], ..Document::default() }));
        model.label_version("v1");

        assert_eq!(model.versions().len(), 1);
        assert_eq!(model.versions()[0].label, "v1");
        assert_eq!(model.versions()[0].journal_head, 1);
        // The label is stamped onto the committed transaction (serializes into
        // the journal artifact).
        assert_eq!(model.journal()[0].label.as_deref(), Some("v1"));
    }

    #[test]
    fn restore_version_is_an_undoable_edit_back_to_the_labeled_state() {
        let mut model = Model::default();
        model.with_txn(|m| m.set_document(Document { layers: vec![make_layer("A")], ..Document::default() }));
        model.label_version("v1");
        // Edit past the version.
        model.with_txn(|m| m.set_document(Document { layers: vec![make_layer("A"), make_layer("B")], ..Document::default() }));
        assert_eq!(model.document().layers.len(), 2);

        assert!(model.restore_version("v1"));
        assert_eq!(model.document().layers.len(), 1, "restored the labeled document");
        // Restore is an ordinary transaction on the linear timeline — undoable.
        assert!(model.can_undo());
        model.undo();
        assert_eq!(model.document().layers.len(), 2, "undo reverts the restore");
    }

    #[test]
    fn restore_version_to_current_state_is_a_noop() {
        let mut model = Model::default();
        model.with_txn(|m| m.set_document(Document { layers: vec![make_layer("A")], ..Document::default() }));
        model.label_version("v1");
        let head = model.journal_head();
        // Already at v1's state — restoring is a no-op (not journaled).
        assert!(model.restore_version("v1"));
        assert_eq!(model.journal_head(), head, "no transaction for a no-op restore");
    }

    // Row 449: `restore_version` names only a transaction it opened, as
    // `with_txn` commits only one it opened: on its own it journals one
    // transaction named "restore version <name>"; reached inside an open
    // transaction it joins it and the caller's name stands. Mirrors the Swift
    // and reference model tests.

    #[test]
    fn restore_version_names_the_transaction_it_opens() {
        let mut model = Model::default();
        model.with_txn(|m| m.set_document(Document { layers: vec![make_layer("A")], ..Document::default() }));
        model.label_version("v1");
        model.with_txn(|m| m.set_document(Document { layers: vec![make_layer("A"), make_layer("B")], ..Document::default() }));
        let before = model.journal().len();

        assert!(model.restore_version("v1"));
        assert_eq!(model.journal().len(), before + 1, "one transaction for the restore");
        assert_eq!(
            model.journal().last().and_then(|t| t.name.as_deref()),
            Some("restore version v1"),
        );
    }

    #[test]
    fn restore_version_inside_an_open_transaction_keeps_the_callers_name() {
        let mut model = Model::default();
        model.with_txn(|m| m.set_document(Document { layers: vec![make_layer("A")], ..Document::default() }));
        model.label_version("v1");
        model.with_txn(|m| m.set_document(Document { layers: vec![make_layer("A"), make_layer("B")], ..Document::default() }));
        let before = model.journal().len();

        model.begin_txn();
        model.name_txn("outer");
        assert!(model.restore_version("v1"));
        model.commit_txn();

        assert_eq!(model.document().layers.len(), 1, "restored the labeled document");
        assert_eq!(model.journal().len(), before + 1, "the restore joined the open transaction");
        assert_eq!(
            model.journal().last().and_then(|t| t.name.as_deref()),
            Some("outer"),
            "the caller's transaction keeps its name",
        );
    }

    #[test]
    fn label_version_relabel_repoints_and_unknown_restore_returns_false() {
        let mut model = Model::default();
        model.with_txn(|m| m.set_document(Document { layers: vec![make_layer("A")], ..Document::default() }));
        model.label_version("v1");
        model.with_txn(|m| m.set_document(Document { layers: vec![make_layer("A"), make_layer("B")], ..Document::default() }));
        model.label_version("v1"); // re-point to the new state

        assert_eq!(model.versions().len(), 1, "re-label re-points, no duplicate");
        assert_eq!(model.versions()[0].journal_head, 2);
        assert!(!model.restore_version("nope"), "unknown version restore is a no-op false");
    }

    // --- A pointer gesture is one transaction (row 526). What a whole drag
    // leaves is the gesture corpus's (`one_drag_one_step.json`, and the law
    // over every drag); these are the parts no document golden shows. Swift
    // mirrors them in `GestureTransactionTests`.

    /// A drag between two of its frames: the press took the snapshot, and one
    /// frame has written unless `still`.
    fn mid_drag(still: bool) -> Model {
        let mut m = Model::default();
        m.edit_document(layers(1));
        m.undo();
        assert!(m.can_redo() && !m.can_undo() && !m.is_modified(), "CONTROL: one edit to redo, nothing else");
        m.begin_gesture();
        m.gesture_event(|m| m.snapshot_txn());
        if !still {
            m.gesture_event(|m| m.edit_document(layers(2)));
        }
        m
    }

    fn layers(n: usize) -> Document {
        Document { layers: (0..n).map(|_| make_layer("A")).collect(), ..Document::default() }
    }

    #[test]
    fn the_history_readers_see_a_drag_before_its_release() {
        for (still, undo, redo, modified) in [(true, false, true, false), (false, true, false, true)] {
            let m = mid_drag(still);
            assert_eq!((m.can_undo(), m.can_redo(), m.is_modified(), m.in_txn()), (undo, redo, modified, false),
                       "still: {still}");
        }
    }

    #[test]
    fn a_press_that_changes_nothing_keeps_redo() {
        let mut m = mid_drag(true);
        m.end_gesture();
        assert!(m.can_redo() && !m.can_undo() && m.journal_head() == 0);
    }

    #[test]
    fn saving_during_a_drag_saves_the_drag_so_far() {
        let mut m = mid_drag(false);
        m.mark_saved();
        assert!(!m.is_modified());
        m.gesture_event(|m| m.edit_document(layers(3)));
        assert!(m.is_modified(), "the rest of the drag is not saved");
        m.end_gesture();
        assert_eq!(m.journal_head(), 2, "before the save, and after it");
        m.undo();
        assert_eq!((m.document().layers.len(), m.is_modified()), (2, false), "one Undo: the saved document");
    }

    #[test]
    fn a_lost_release_does_not_swallow_the_next_edit() {
        // The release never comes. An edit from a menu is its own step, and so
        // is the next drag.
        let mut m = mid_drag(false);
        m.edit_document(layers(5));
        assert_eq!(m.journal_head(), 2);
        m.gesture_event(|m| m.edit_document(layers(6)));
        m.begin_gesture();
        assert_eq!(m.journal_head(), 3, "a press ends the gesture before it");
        m.gesture_event(|m| m.edit_document(layers(7)));
        assert_eq!(m.journal_head(), 4, "no doc.snapshot in this gesture: each edit is its own step");
    }

    #[test]
    fn redo_and_a_version_label_settle_the_drag() {
        let mut m = mid_drag(false);
        m.redo();
        assert_eq!((m.document().layers.len(), m.journal_head()), (2, 1), "nothing to redo after the drag's edit");
        let mut m = mid_drag(false);
        m.label_version("v");
        assert_eq!((m.journal()[0].label.as_deref(), m.versions()[0].journal_head), (Some("v"), 1));
    }

    // --- A transaction still open, as a typing session's is until it ends
    // (row 531). Swift: the arms of the same names.

    #[test]
    fn an_open_edit_counts_as_unsaved() {
        let mut m = Model::default();
        m.begin_txn();
        assert!(!m.is_modified() && !m.can_undo(), "opened, nothing written");
        m.set_document(layers(2));
        assert!(m.is_modified() && m.can_undo());
        m.commit_txn();
        assert!(m.is_modified() && m.can_undo());
    }

    #[test]
    fn saving_saves_what_an_open_transaction_holds() {
        let mut m = Model::default();
        m.begin_txn();
        m.set_document(layers(2));
        m.mark_saved();
        assert!(!m.is_modified(), "it is in the file");
        m.begin_txn();
        m.set_document(layers(3));
        m.commit_txn();
        assert!(m.is_modified());
        m.undo();
        assert_eq!((m.document().layers.len(), m.is_modified()), (2, false), "one Undo: the saved document");
    }

    #[test]
    fn undo_takes_back_an_open_edit_and_no_more() {
        let mut m = Model::default();
        m.edit_document(layers(2));
        m.mark_saved();
        m.begin_txn();
        m.set_document(layers(3));
        m.undo();
        assert_eq!((m.document().layers.len(), m.is_modified(), m.in_txn()), (2, false, false), "the saved document");
        m.redo();
        assert_eq!((m.document().layers.len(), m.is_modified()), (3, true));
        m.undo();
        m.undo();
        assert_eq!((m.document().layers.len(), m.is_modified(), m.can_undo()), (1, true, false));
    }

    #[test]
    fn a_proposal_waits_for_the_release() {
        let mut m = mid_drag(false);
        assert_eq!(m.propose("p", "agent", "n", &[]), Err(ProposalRefusal::TransactionOpen));
        m.end_gesture();
        assert_eq!(m.propose("p", "agent", "n", &[]), Ok(()));
    }

    #[test]
    fn a_cancelled_gesture_takes_no_more_steps_together() {
        // After Escape the gesture holds nothing; a tool that went on editing
        // would do it step by step, as with no snapshot.
        let mut m = mid_drag(false);
        m.gesture_event(|m| m.abort_txn());
        assert_eq!((m.document().layers.len(), m.journal_head(), m.can_redo()), (1, 0, true));
        m.gesture_event(|m| m.edit_document(layers(3)));
        assert_eq!(m.journal_head(), 1);
    }

    /// Undo in the middle ends the drag, and Redo still leads to where it was.
    #[test]
    fn the_rest_of_an_undone_drag_writes_nothing_and_keeps_redo() {
        let mut m = mid_drag(false);
        m.undo();
        m.gesture_event(|m| m.edit_document(layers(3)));
        m.gesture_event(|m| { m.snapshot_txn(); m.edit_document(layers(4)) });
        assert_eq!((m.document().layers.len(), m.journal_head(), m.can_undo(), m.can_redo()), (1, 0, false, true));
        m.end_gesture();
        m.redo();
        assert_eq!((m.document().layers.len(), m.can_redo()), (2, false), "the drag as far as it had come");
        // The next press is a new drag.
        m.begin_gesture();
        m.gesture_event(|m| { m.snapshot_txn(); m.edit_document(layers(5)) });
        m.end_gesture();
        assert_eq!((m.document().layers.len(), m.journal_head()), (5, 2));
    }

    #[test]
    fn a_gesture_inside_an_open_transaction_joins_it() {
        let mut m = Model::default();
        m.begin_txn();
        m.begin_gesture();
        m.gesture_event(|m| { m.snapshot_txn(); m.edit_document(layers(1)) });
        m.gesture_event(|m| m.edit_document(layers(2)));
        m.end_gesture();
        assert!(m.in_txn(), "the caller's to commit");
        m.commit_txn();
        assert_eq!(m.journal_head(), 1);
    }

    /// The record of a drag is one move, and it replays: Alt pressed and let go
    /// again restores the preview, which undoes the ops since it was captured.
    #[test]
    fn a_drags_record_is_one_move_and_replays() {
        use crate::document::op_apply::op_apply;
        let start = || Model::new(crate::geometry::svg::svg_to_document(
            &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../test_fixtures/svg/two_ided_rects.svg")).unwrap()), None);
        let op = |name: &str, dx: f64| serde_json::json!({"op": name, "dx": dx, "dy": 0.0});
        let run = |m: &mut Model, name: &str, dx: f64| m.gesture_event(|m| op_apply(m, &op(name, dx)).unwrap());
        let mut m = start();
        op_apply(&mut m, &serde_json::json!({"op": "select_by_ids", "ids": ["a"]})).unwrap();
        m.begin_gesture();
        // One move before the preview is captured, two after it, then back.
        m.gesture_event(|m| { m.snapshot_txn(); op_apply(m, &op("move_selection", 1.0)).unwrap(); m.capture_preview_snapshot() });
        run(&mut m, "move_selection", 2.0);
        run(&mut m, "move_selection", 4.0);
        m.gesture_event(|m| { m.restore_preview_snapshot(); op_apply(m, &op("copy_selection", 8.0)).unwrap(); });
        run(&mut m, "move_selection", 16.0);
        m.gesture_event(|m| { m.restore_preview_snapshot(); op_apply(m, &op("move_selection", 32.0)).unwrap(); });
        run(&mut m, "move_selection", 64.0);
        m.end_gesture();
        let [txn] = m.journal() else { panic!("{} transactions", m.journal().len()) };
        let record: Vec<(&str, f64)> = txn.ops.iter().map(|o| (o.op.as_str(), o.params["dx"].as_f64().unwrap())).collect();
        assert_eq!(record, [("move_selection", 1.0), ("move_selection", 96.0)],
                   "a move from before the preview is not added to: a restore must be able to drop the rest");
        let mut replay = start();
        op_apply(&mut replay, &serde_json::json!({"op": "select_by_ids", "ids": ["a"]})).unwrap();
        for o in &txn.ops {
            op_apply(&mut replay, &o.params).unwrap();
        }
        assert_eq!(document_to_test_json(replay.document()), document_to_test_json(m.document()));
    }

    #[test]
    fn plain_write_guard_detects_unremapped_structural_writes_and_allows_inplace_and_append() {
        use std::rc::Rc;
        use crate::geometry::element::{CommonProps, Element, GroupElem, Mask, RectElem, Transform};
        use crate::geometry::live::{LiveVariant, TransformedElem};
        let masked_rect = |id: &str, x: f64| -> Rc<Element> {
            let mc = Element::Rect(RectElem {
                x: 0.0, y: 0.0, width: 5.0, height: 5.0, rx: 0.0, ry: 0.0,
                fill: None, stroke: None, fill_gradient: None, stroke_gradient: None,
                common: CommonProps::default(),
            });
            let mask = Some(Box::new(Mask {
                subtree: Box::new(Element::Group(GroupElem {
                    children: vec![Rc::new(mc)],
                    common: CommonProps::default(),
                    isolated_blending: false,
                    knockout_group: false,
                })),
                clip: true, invert: false, disabled: false, linked: true, unlink_transform: None,
            }));
            Rc::new(Element::Rect(RectElem {
                x, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
                fill: None, stroke: None, fill_gradient: None, stroke_gradient: None,
                common: CommonProps { id: Some(id.into()), mask, ..Default::default() },
            }))
        };
        let r0 = masked_rect("a", 0.0);
        let r1 = masked_rect("b", 20.0);
        let mut doc = Document::default();
        doc.layers[0].children_mut().unwrap().push(r0.clone());
        doc.layers[0].children_mut().unwrap().push(r1.clone());
        let mut m = Model::new(doc.clone(), None);
        m.editing_target = EditingTarget::Mask(vec![0, 1]);

        // Structural delete, insert-before, reorder, and wrap are all detected.
        assert!(m.plain_write_moved_open_focus(&doc.delete_element(&vec![0, 0])));
        assert!(m.plain_write_moved_open_focus(&doc.insert_element_after(&vec![0, 0], id_rect("ins"))));
        let mut swapped = doc.clone();
        swapped.layers[0].children_mut().unwrap().swap(0, 1);
        assert!(m.plain_write_moved_open_focus(&swapped));
        let wrapped = doc.replace_element(
            &vec![0, 1],
            Element::Live(LiveVariant::Transformed(TransformedElem::new(
                r1.clone(),
                Transform::scale(2.0, 2.0),
                true,
            ))),
        );
        assert!(m.plain_write_moved_open_focus(&wrapped));

        // Controls: in-place edit, pure end-append, and paste with
        // preserve_layers (appending to an existing layer AND creating a new
        // layer) are allowed without tripping the guard.
        let mut moved = (*r1).clone();
        if let Element::Rect(ref mut re) = moved {
            re.x = 25.0;
        }
        assert!(!m.plain_write_moved_open_focus(&doc.replace_element(&vec![0, 1], moved)));
        let mut appended = doc.clone();
        appended.layers[0].children_mut().unwrap().push(Rc::new(id_rect("tail")));
        assert!(!m.plain_write_moved_open_focus(&appended));
        m.edit_document(appended);
        assert_eq!(m.document().layers[0].children().unwrap().len(), 3);
        let mut pasted_new_layer = m.document().clone();
        pasted_new_layer.layers[0].children_mut().unwrap().push(Rc::new(id_rect("pasted")));
        pasted_new_layer.layers.push(Element::Layer(crate::geometry::element::LayerElem {
            children: vec![Rc::new(id_rect("other"))],
            common: CommonProps { name: Some("Ground".into()), ..Default::default() },
            isolated_blending: false,
            knockout_group: false,
            color: None, prints: true,
        }));
        assert!(!m.plain_write_moved_open_focus(&pasted_new_layer));
        m.edit_document(pasted_new_layer);
        assert_eq!(m.document().layers.len(), 2);
        assert_eq!(m.editing_target, EditingTarget::Mask(vec![0, 1]));
    }
}
