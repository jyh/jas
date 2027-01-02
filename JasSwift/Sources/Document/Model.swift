import Foundation
import Combine
import Collections

/// The target that drawing tools operate on. The default is the
/// document's normal content; mask-editing mode switches the
/// target to a specific element's mask subtree so new shapes land
/// inside ``element.mask.subtree`` instead of the selected layer.
/// Mirrors ``EditingTarget`` in ``jas_dioxus``. OPACITY.md
/// §Preview interactions.
public enum EditingTarget: Equatable {
    /// The document's normal content (default).
    case content
    /// Mask-editing mode: the element at ``path`` has its mask
    /// subtree as the drawing target.
    case mask([Int])
}

private var nextUntitled = 1

/// A named version point (OP_LOG.md Increment 3a / VISION.md §6.9). Stores the
/// document + paired index at a labeled journal cursor position so
/// ``Model/restoreVersion(_:)`` is O(1) and sound regardless of whether the
/// intervening transactions carry replayable ops. Mirrors Rust's `Version`.
public struct Version {
    public var label: String
    public var journalHead: Int
    public var document: Document
    public var idIndex: IdIndex

    public init(label: String, journalHead: Int, document: Document, idIndex: IdIndex) {
        self.label = label
        self.journalHead = journalHead
        self.document = document
        self.idIndex = idIndex
    }
}

private func freshFilename() -> String {
    let name = "Untitled-\(nextUntitled)"
    nextUntitled += 1
    return name
}

/// Highest `N` among `Untitled-N` names in `filenames` (0 if none). Pure —
/// the unit-testable core of `advanceNextUntitledPast`.
func maxUntitledN(_ filenames: [String]) -> Int {
    filenames.compactMap { name -> Int? in
        guard name.hasPrefix("Untitled-") else { return nil }
        return Int(name.dropFirst("Untitled-".count))
    }.max() ?? 0
}

/// Bump the `Untitled-N` counter past any names already in use (e.g. from
/// session restore) so the next `freshFilename()` cannot collide. Without
/// this, restoring a session containing `Untitled-1` then File > New produces
/// a second `Untitled-1`. Mirrors OCaml / Python / Rust. Only moves forward.
func advanceNextUntitledPast(_ filenames: [String]) {
    nextUntitled = max(nextUntitled, maxUntitledN(filenames) + 1)
}

/// Why a write is deliberately NOT undoable — the required classification of
/// every ``Model/setDocumentUnbracketed(_:intent:)`` call (Arc 1 S1,
/// census-frozen 2026-07-23). Mirrors Rust `NonUndoableIntent` in `model.rs`
/// (which carries the full census table; both ports froze the same variant
/// list from the same census).
///
/// Census summary (production sites at freeze; both active ports):
/// - ``selection`` — 9 Swift / 10 Rust sites: selection-only writes — the
///   `Controller` select family, layers-panel row select
///   (`YamlPanelBodyView`), tool-change selection restore
///   (`CanvasSubwindow`), and (Rust) canvas click-select.
/// - ``previewReapply`` — 3 Swift / 3 Rust sites: the dialog-preview
///   transform applies (`scaleApply` / `rotateApply` / `shearApply` in
///   `YamlToolEffects`), written out-of-band off the preview snapshot; only
///   the CONFIRM path journals (OP_LOG.md §8.4).
/// - ``liveDrag`` — 3 Swift / 3 Rust sites: per-tick writes inside a drag —
///   the artboard tool's live frames (`artboardDragWrite`, each on the
///   document restored from before the drag) and
///   the per-tick color apply during a picker drag (`mapSelectionFillLive` /
///   `mapSelectionStrokeLive`). The colour ticks take no checkpoint at their
///   start, so their first tick keeps the pre-drag document
///   (`beginLiveGesture`) and the release's commit checkpoints THAT; an
///   artboard drag's commit restores that document first, so its own
///   checkpoint is it. Either way the whole drag is one undo step back to
///   before it.
/// - ``testOnly`` — test-fixture seeding, routed via the test-target-only
///   `setDocumentForTest` extension (so production code cannot reach it; the
///   Rust twin additionally debug-asserts `cfg!(test)`).
///
/// NOT variants, per the census: `viewState` (zero production view-state
/// writes go through this channel in either port — view state lives outside
/// the `Document`), and `historyNav` (undo/redo write via the `didSet`
/// chokepoint with a snapshot-carried index; neither port routes history
/// navigation through this channel).
public enum NonUndoableIntent {
    /// The new document differs from the old ONLY in selection state.
    case selection
    /// The new document differs from the old ONLY in `selectedLayer`, the
    /// target layer a Layers row click sets (`set_target_layer`, STATUS-jas
    /// item 38 (iii)): a click must not cost an undo step. Mirrors Rust
    /// `NonUndoableIntent::ActiveLayer`.
    case activeLayer
    /// Dialog-preview re-apply off the captured preview snapshot; the
    /// CONFIRM path journals separately.
    case previewReapply
    /// Per-tick write inside a drag gesture; undo is captured once at the
    /// gesture boundary.
    case liveDrag
    /// Test-fixture seeding; production code must never pass it (the
    /// test-target-only `setDocumentForTest` helper is its sole caller).
    case testOnly
}

/// True iff `new` differs from `old` in AT MOST the `selection` field — the
/// debug-only validation behind ``NonUndoableIntent/selection`` (the Selection
/// teeth). `Document` IS `Equatable`, so ALIGN the selection field (copy
/// `old` with `new`'s selection) and let the synthesized `==` decide: if the
/// aligned `old` equals `new`, the only field that changed was the selection.
/// `selectedLayer` (the active-layer cursor) is deliberately NOT aligned away
/// — no production Selection site writes it, and a future site that does should
/// surface here for review. Only ever CALLED from an `assert` (debug/test
/// builds; stripped under `-O`), so its O(document) compare shares the cost
/// class of the debug id-index-rebuild gate. Mirrors Rust
/// `differs_only_in_selection` (model.rs).
func differsOnlyInSelection(_ old: Document, _ new: Document) -> Bool {
    old.replacing(selection: new.selection) == new
}

/// The transaction being accumulated between ``Model/beginTxn()`` and
/// ``Model/commitTxn()`` (OP_LOG.md Increment 2). ``name`` / ``ops`` are
/// populated by the op-apply path; ``genAtBegin`` snapshots the generation at
/// the owning ``beginTxn`` so ``commitTxn`` can detect a zero-write
/// transaction without serializing. Mirrors Rust's `PendingTxn`.
private struct PendingTxn {
    var name: String? = nil
    /// The journal `actor` to commit under; nil = the artist. Set only by
    /// ``Model/acceptProposal(_:)`` (docs/AGENT_API.md §2). Mirrors Rust.
    var actor: String? = nil
    var ops: [PrimitiveOp] = []
    var genAtBegin: UInt64
    /// The gesture in flight holds it open to the gesture's end
    /// (``Model/snapshotTxn()``).
    var held = false
    /// How many of `ops` had run when `doc.preview.capture` took its document
    /// inside this transaction: a restore of that document undoes the rest.
    var opsAtPreview: Int? = nil
    /// Structural path remaps applied inside this transaction, stored on the
    /// undo checkpoint so undo/redo keep focus paths aligned.
    var remaps: [PathRemap] = []
}

/// A pointer gesture in flight: from a press to its release, or to the tool
/// being left (``Model/beginGesture()``). Mirrors Rust's `Gesture`.
private struct Gesture {
    /// One of its events is running (``Model/gestureEvent(_:)``).
    var inEvent = false
    /// `doc.snapshot` has run in it, so its edits are one transaction.
    var holds = false
    /// That transaction, set aside between two events.
    var parked: PendingTxn? = nil
    /// Undo came in the middle of it: the rest of it writes nothing.
    var over = false
}

/// Continue `prev` by `new` when `new` only moves further what `prev` moved:
/// the offsets are summed into `prev` and `new` is spent. `prev` is either
///  - a copy, whose duplicate `new` then drags. The targets are not compared: a
///    copy records its SOURCE ids and the duplicate is born without one; or
///  - the same move verb on the same targets, with no parameter but `dx` and
///    `dy` differing.
/// False, and nothing changes, for any other pair. Mirrors Rust's
/// `continue_move`.
private func continueMove(_ prev: inout PrimitiveOp, _ new: PrimitiveOp) -> Bool {
    guard ["move_selection", "move_by_ids"].contains(new.op) else { return false }
    func offset(_ op: PrimitiveOp, _ k: String) -> Double { jsonNumber(op.params[k]) ?? 0 }
    func butOffset(_ op: PrimitiveOp) -> String {
        canonicalRecordedValue(op.params.filter { $0.key != "dx" && $0.key != "dy" })
    }
    let copied = ["copy_selection", "copy_by_ids"].contains(prev.op)
    let sameMove = prev.op == new.op && prev.targets == new.targets && butOffset(prev) == butOffset(new)
    guard copied || sameMove else { return false }
    for k in ["dx", "dy"] { prev.params[k] = offset(prev, k) + offset(new, k) }
    return true
}

/// A pending agent proposal (docs/AGENT_API.md §2). Mirrors Rust's `Proposal`.
private struct Proposal {
    let id: String
    let actor: String
    let name: String
    let ops: [[String: Any]]
    /// The document before the preview was applied.
    let held: Document
}

/// Why a proposal call was refused. Every refusal leaves the document and the
/// journal unchanged. Mirrors Rust's `ProposalRefusal`.
public enum ProposalRefusal: Equatable {
    case anotherPending(String)
    case transactionOpen
    case notPending(String)
    case opFailed(String)
}

/// THE PASTE RUN — `workspace/actions.yaml` paste, "Repeated pastes stack with
/// cumulative offsets". A pair: WHAT the run is counting, and HOW MANY offset
/// pastes of it have landed. The Nth consecutive paste of one payload lands at
/// `N * baseStep` from the source.
///
/// `payload` is the RAW CLIPBOARD STRING — the text a port read off the system
/// pasteboard, or the `svg` fragment markup the corpus supplies. Keying the run
/// to the payload rather than to a copy hook is what makes the reset rule hold
/// without the paste path knowing anything about the pasteboard: a paste whose
/// payload differs starts a new run, so a copy of DIFFERENT artwork resets the
/// offset — INCLUDING AN EXTERNAL COPY from another application, which no in-app
/// hook could see. A copy of the SAME artwork does not reset, because the slot
/// at `+baseStep` already holds the previous paste and landing a second copy
/// exactly on top of one is the single outcome the offset exists to prevent.
///
/// TWO CONSEQUENCES, both banked rather than ruled: markup differing only in
/// whitespace is a different payload and restarts the run; and the run is a
/// SINGLE SLOT, so copying B between two pastes of A loses A's count and the
/// next A lands back on the first. Both are pinned by probes. Mirrors Rust
/// `PasteRun`.
public struct PasteRun: Equatable {
    /// The clipboard payload this run counts, exactly as the paste path
    /// received it.
    public let payload: String
    /// How many OFFSET pastes of `payload` have landed. Never 0 once set: a run
    /// is created BY its first paste.
    public let count: UInt32
}

/// One undo/redo checkpoint: the document, its paired id index, and the paste
/// run as it stood at that moment.
///
/// A NAMED STRUCT rather than the tuple this used to be, deliberately. Adding
/// `pasteRun` to a `(Document, IdIndex)` tuple would have compiled at every site
/// that destructured two elements and silently dropped the third; naming the
/// fields makes the COMPILER enumerate every site in this file. Same discipline
/// as the copy-site omission class (EDIT_SEMANTICS_FREEZE.md 3.1), which has
/// bitten this project five times. Mirrors Rust `Checkpoint`.
///
/// The paste run rides HERE, and nowhere else, because that is what makes
/// undo-then-paste equal redo: `beginTxn` captures the PRE-edit run, so undoing
/// a paste restores the count that paste incremented and the next paste lands
/// exactly where the undone one did. A run that outlived the artwork it counts
/// would leave a HOLE — a slot the artist can see is empty and cannot fill by
/// pasting — which is the same class of defect as a save-state table whose
/// lifetime does not match what it describes.
private struct Checkpoint {
    let doc: Document
    let index: IdIndex
    let pasteRun: PasteRun?
    var remaps: [PathRemap] = []
}

/// Observable model that holds the current document.
///
/// Views register callbacks via onDocumentChanged to be notified
/// whenever the document is replaced.
public class Model: ObservableObject {
    // ── RESOLVEDHIT follow-up: an identity that is never REUSED ────────────
    //
    // The recompute cache is epoched on (owner, generation). `owner` was
    // `ObjectIdentifier(model)` — which is the object's ADDRESS, and addresses
    // are recycled the moment a Model deallocates. Two Models that never
    // coexist can therefore share an owner token, and two freshly-built ones
    // also share a generation, so the epoch matched and a stale entry was
    // served. It surfaced as `reference geometry recompute cache diverged from
    // fresh eval` on roughly one test run in four.
    //
    // This is ABA, and the irony is on the record: the RESOLVEDHIT commit named
    // ABA as the hazard a POINTER cannot rule out, gave Rust an epoch call to
    // close it, and then used an address as identity on this side.
    //
    // A monotonic counter is never reused within a process, so the collision
    // cannot recur however the allocator behaves.
    private static let identityLock = NSLock()
    private static var identityCounter: UInt64 = 0
    private static func nextIdentity() -> UInt64 {
        identityLock.lock()
        defer { identityLock.unlock() }
        identityCounter &+= 1
        return identityCounter
    }

    /// Process-unique, never-reused identity for cache epoching. NOT the
    /// object's address: see the note above.
    public let recomputeIdentity: UInt64 = Model.nextIdentity()

    /// The current document. The setter is `private(set)`, so external code
    /// CANNOT write `model.document = ...`; it must funnel through one of the
    /// three intent methods (`setDocument` / `editDocument` /
    /// `setDocumentUnbracketed`) below. That makes the transaction-bracket
    /// enforcement in `setDocument` UNBYPASSABLE at compile time (a stray bare
    /// undoable write is a compile error, not a runtime gamble) — the strongest
    /// form of the OP_LOG.md Increment 1 enforced chokepoint, stronger than the
    /// runtime-routed property setter Python/OCaml use because Swift can make the
    /// write itself unreachable from outside. SwiftUI binding observation and
    /// external READS still work (only the *setter* is restricted).
    ///
    /// The `didSet` remains the BYTE-LEVEL chokepoint (index refresh / generation
    /// bump / notify); the three methods are the INTENT chokepoint layered on top.
    @Published public private(set) var document: Document {
        didSet {
            // The document setter is the single mutation chokepoint
            // (every edit goes through `model.document = ...`), so refresh
            // the paired id->element index here (REFERENCE_GRAPH.md §2.4
            // Phase 4b, Option B "rebuild-at-chokepoint"). undo/redo restore
            // a SNAPSHOT-CARRIED index in O(1) instead of rebuilding, so they
            // hand it in via `restoringIndex`; every other write rebuilds.
            if let carried = restoringIndex {
                idIndex = carried
                restoringIndex = nil
            } else {
                refreshIdIndex()
            }
            // Phase 4c: bump the modification generation on every document
            // write (the chokepoint covers normal edits, undo/redo, and
            // preview restore). Read at the paint entry to epoch the
            // reference-geometry recompute cache: any edit changes the
            // generation and drops the cache. Mirrors Rust `Model.generation`.
            generation &+= 1
            let appliedRemaps = activeRemaps
            activeRemaps = nil
            if let remaps = appliedRemaps {
                applyFocusRemaps(oldValue, remaps)
                watchTyping(oldValue, remaps: remaps.isEmpty ? nil : remaps)
            } else {
                watchTyping(oldValue, remaps: nil)
            }
            // Row 78: a selection change reveals the selection in the Layers
            // tree (collapsed ancestors open). Here, at the chokepoint, so a
            // canvas click, an undo and a script step all reach it, and the
            // tree's draw never writes the store.
            // Row 891: when structural remaps ran, a selection whose paths are
            // all the remapped image of the previous selection did not change
            // by identity (the same selected shape merely shifted under a drop,
            // delete, or undo), so keep collapsed ancestors shut.
            let nonEmptyRemaps = appliedRemaps.flatMap { $0.isEmpty ? nil : $0 }
            let selectionChangedByIdentity: Bool = {
                if oldValue.selection == document.selection { return false }
                guard let rms = nonEmptyRemaps else { return true }
                let oldMapped: Set<ElementPath> = Set(oldValue.selection.compactMap { es in
                    var cur: ElementPath? = es.path
                    for rm in rms {
                        guard let c = cur else { return nil }
                        cur = rm.mapPath(c)
                    }
                    return cur
                })
                return !document.selection.allSatisfy { oldMapped.contains($0.path) }
            }()
            if selectionChangedByIdentity {
                revealLayersSelection(model: self)
            }
            if oldValue.selection != document.selection || nonEmptyRemaps != nil {
                // ALIGN.md §Panel state: a selection change that leaves the
                // Align key out clears it, on every route (row 466).
                syncAlignKeyObjectFromSelection(model: self, store: stateStore, previous: oldValue, remaps: nonEmptyRemaps)
            }
            notify()
        }
    }

    // MARK: - Intent chokepoint (OP_LOG.md Increment 1, enforced)
    //
    // Three writes funnel into the `document` setter (the byte-level chokepoint),
    // mirroring jas_dioxus `model.rs`, jas `model.py`, and jas_ocaml `model.ml`:
    //   - `setDocument`            — UNDOABLE write; asserts `isInTxn` is open.
    //   - `editDocument`           — SELF-BRACKETING undoable write (opens and
    //                                commits its own txn when none is open, else
    //                                joins the caller). What Controller mutators
    //                                use, so a standalone edit is a complete
    //                                one-step undo and a nested one joins the
    //                                owning action.
    //   - `setDocumentUnbracketed` — sanctioned NON-undoable write (selection /
    //                                preview re-apply / live drag / test setup,
    //                                stated per-call via `NonUndoableIntent`);
    //                                never asserts (OP_LOG.md §7/§8).
    // The distinct names let the live `isInTxn` guard in `setDocument` tell
    // "deliberately not undoable" from "forgot to open a transaction": the former
    // says so by calling `setDocumentUnbracketed` directly.

    /// True if a plain (unremapped) document write moved, removed, wrapped, or
    /// unwrapped an open focus path (or shifted its ancestor container in a way
    /// that is not a pure end-append). Checked by `assert` in `setDocument(_:)`
    /// and `editDocument(_:)` so any future structural writer that forgets
    /// `editDocument(_:remap:)` fails immediately in debug/test builds.
    /// Mirrors Rust `Model::plain_write_moved_open_focus`.
    public func plainWriteMovedOpenFocus(_ newDoc: Document) -> Bool {
        var openPaths: [ElementPath] = []
        if case .mask(let p) = editingTarget { openPaths.append(p) }
        if let p = maskIsolationPath { openPaths.append(p) }
        if let s = currentEditSession, s.isOpen { openPaths.append(s.path) }
        if let kp = alignPathValue(stateStore.getPanel("align_panel_content", "key_object_path"))
            ?? alignPathValue(stateStore.get("align_key_object_path")) {
            openPaths.append(kp)
        }
        if openPaths.isEmpty { return false }

        func sameElementKind(_ a: Element, _ b: Element) -> Bool {
            switch (a, b) {
            case (.rect, .rect), (.ellipse, .ellipse), (.line, .line), (.polyline, .polyline),
                 (.polygon, .polygon), (.path, .path), (.text, .text), (.textPath, .textPath),
                 (.group, .group), (.layer, .layer):
                return true
            case (.live(.compoundShape), .live(.compoundShape)),
                 (.live(.reference), .live(.reference)),
                 (.live(.recorded), .live(.recorded)),
                 (.live(.generated), .live(.generated)),
                 (.live(.transformed), .live(.transformed)):
                return true
            default:
                return false
            }
        }

        func slotUnchangedOrAppended(_ oldEl: Element, _ newEl: Element) -> Bool {
            if oldEl == newEl { return true }
            if !sameElementKind(oldEl, newEl) || oldEl.id != newEl.id { return false }
            switch (oldEl, newEl) {
            case (.layer(let ol), .layer(let nl)):
                guard ol.name == nl.name, nl.children.count >= ol.children.count else { return false }
                return zip(ol.children, nl.children).allSatisfy { slotUnchangedOrAppended($0, $1) }
            case (.group(let og), .group(let ng)):
                guard ng.children.count >= og.children.count else { return false }
                return zip(og.children, ng.children).allSatisfy { slotUnchangedOrAppended($0, $1) }
            default:
                return false
            }
        }

        let oldDoc = document
        for p in openPaths {
            guard let oldEl = oldDoc.tryGetElement(p) else { continue }
            guard let newEl = newDoc.tryGetElement(p) else { return true }
            for d in 0..<p.count {
                let idx = p[d]
                if d == 0 {
                    if newDoc.layers.count < oldDoc.layers.count { return true }
                    if newDoc.layers.count > oldDoc.layers.count {
                        for i in 0..<idx {
                            if !slotUnchangedOrAppended(.layer(oldDoc.layers[i]), .layer(newDoc.layers[i])) {
                                return true
                            }
                        }
                        let oi = Element.layer(oldDoc.layers[idx])
                        let ni = Element.layer(newDoc.layers[idx])
                        if d + 1 < p.count {
                            if oldDoc.layers[idx].id != newDoc.layers[idx].id
                                || oldDoc.layers[idx].name != newDoc.layers[idx].name {
                                return true
                            }
                        } else if !slotUnchangedOrAppended(oi, ni)
                            && (oi.id == nil || oi.id != ni.id) {
                            return true
                        }
                    }
                } else {
                    let prefix = Array(p.prefix(d))
                    let oldKids = oldDoc.tryGetElement(prefix)?.pathChildren ?? []
                    let newKids = newDoc.tryGetElement(prefix)?.pathChildren ?? []
                    if newKids.count < oldKids.count { return true }
                    if newKids.count > oldKids.count {
                        for i in 0..<idx {
                            if !slotUnchangedOrAppended(oldKids[i], newKids[i]) {
                                return true
                            }
                        }
                        let oi = oldKids[idx]
                        let ni = newKids[idx]
                        if d + 1 < p.count {
                            let sameLayerName: Bool
                            if case .layer(let ol) = oi, case .layer(let nl) = ni {
                                sameLayerName = ol.name == nl.name
                            } else {
                                sameLayerName = true
                            }
                            if !sameElementKind(oi, ni) || oi.id != ni.id || !sameLayerName {
                                return true
                            }
                        } else if !slotUnchangedOrAppended(oi, ni)
                            && (oi.id == nil || oi.id != ni.id) {
                            return true
                        }
                    }
                }
            }
            for d in 1...p.count {
                let q = Array(p.prefix(d))
                guard let oe = oldDoc.tryGetElement(q), let ne = newDoc.tryGetElement(q) else {
                    return true
                }
                let oeTr: Bool
                if case .live(.transformed) = oe { oeTr = true } else { oeTr = false }
                let neTr: Bool
                if case .live(.transformed) = ne { neTr = true } else { neTr = false }
                if oeTr != neTr { return true }

                let oeGrp: Bool
                if case .group = oe { oeGrp = true } else { oeGrp = false }
                let neGrp: Bool
                if case .group = ne { neGrp = true } else { neGrp = false }
                let oeRef: Bool
                if case .live(.reference) = oe { oeRef = true } else { oeRef = false }
                if oeGrp != neGrp && !oeRef { return true }
            }
            if let oldId = oldEl.id, newEl.id != oldId {
                if newDoc.elementIds.contains(oldId) { return true }
            }
        }
        return false
    }

    /// Replace the document — the committing write for UNDOABLE mutations. The
    /// `assert(isInTxn)` is LIVE (OP_LOG.md Increment 1, enforced chokepoint):
    /// any undoable edit that skipped the transaction bracket fails the test
    /// suite, so the journal cursor is complete by construction. Swift
    /// `assert` is compiled only into debug (`-Onone`) builds — the whole
    /// test suite runs in debug, like the id-index gate — and is stripped
    /// under plain `-O` (release), not just `-Ounchecked`.
    /// Self-bracketing mutators use ``editDocument(_:)``; sanctioned
    /// non-undoable writes use ``setDocumentUnbracketed(_:intent:)`` (which
    /// never asserts on the bracket). Mirrors the Rust `set_document`.
    ///
    /// Bracket-violation semantics (Arc 1 S1c, ratified 2026-07-22, mirroring
    /// Rust):
    /// - debug/CI: the `assert` is the referee — a stray un-bracketed
    ///   undoable write aborts and fails the suite (the WriteChokepointTests
    ///   exit test pins this).
    /// - release (`assert` stripped): the failure guarded here is a MISSING
    ///   JOURNAL/UNDO CHECKPOINT, not byte corruption — the write itself
    ///   executes correctly either way. The fall-through below logs loudly
    ///   and self-brackets the stray write (``editDocument(_:)`` semantics):
    ///   the journal stays complete and the app survives.
    public func setDocument(_ doc: Document) {
        assert(isInTxn,
            "setDocument outside a transaction: undoable edits use beginTxn/" +
            "commitTxn or withTxn; Controller mutators use editDocument; " +
            "non-undoable writes (selection, preview, live-drag, test setup) " +
            "use setDocumentUnbracketed.")
        assert(typingWrites || !plainWriteMovedOpenFocus(doc),
            "setDocument moved or removed an open focus path without a PathRemap: " +
            "use editDocument(_:remap:) for structural edits.")
        if !isInTxn {
            // Release fail-safe (S1c): reachable only when the assert above
            // is stripped (release). Log loudly, then self-bracket so the
            // stray write still lands as a complete one-step transaction.
            NSLog("[jas] setDocument outside a transaction; self-bracketing " +
                  "the stray write (journal-complete fail-safe, see " +
                  "Model.setDocument)")
            editDocument(doc)
            return
        }
        document = doc
    }

    /// Self-bracketing undoable write: if no transaction is open, wrap this edit
    /// in its own begin/commit (one undo step); if one is already open, just
    /// write (joining the caller's transaction). This is what the ``Controller``
    /// mutators use, so a standalone call (a unit test, or a direct Controller
    /// call) is a complete one-step undo, while the same method called inside a
    /// UI ``withTxn(_:)`` / ``beginTxn()`` joins that action — production behavior
    /// is unchanged, and no test needs an explicit bracket. Distinct from
    /// ``setDocument(_:)`` (asserts a transaction is open) and
    /// ``setDocumentUnbracketed(_:)`` (non-undoable). Mirrors the Rust
    /// `edit_document`.
    public func editDocument(_ doc: Document) {
        assert(typingWrites || !plainWriteMovedOpenFocus(doc),
            "editDocument moved or removed an open focus path without a PathRemap: " +
            "use editDocument(_:remap:) for structural edits.")
        let opened = !isInTxn
        if opened { beginTxn() }
        document = doc
        // A transaction opened HERE inside an action's batch takes the action's
        // name at ``beginTxn()`` (row 155): a panel host's key write (the
        // Gradient menu's `gradient_stops`) reaches the document through this,
        // so without it the journal held `{name: nil, ops: []}` where the
        // engine holds `{name: gradient_reverse, ops: []}`.
        if opened { commitTxn() }
    }

    /// Structural edit write: updates `document` while remapping focus paths
    /// (`editingTarget`, `maskIsolationPath`, `currentEditSession`) via `remap`
    /// and recording `remap` on the transaction so undo/redo keep them aligned.
    /// Mirrors Rust `Model::edit_document_with_remap`.
    public func editDocument(_ doc: Document, remap: PathRemap) {
        let opened = !isInTxn
        if opened { beginTxn() }
        pendingTxn?.remaps.append(remap)
        activeRemaps = [remap]
        document = doc
        if opened { commitTxn() }
    }

    /// The action whose effect batch is running, set by the batch's journal
    /// owner (`runEffects`, OP_LOG.md §9) for its duration and read only by
    /// ``beginTxn()``, so every bracket that opens a transaction inside the
    /// batch names it (rows 155, 415). `nil` outside an action.
    public var batchActionName: String? = nil

    /// Committing write for sanctioned NON-undoable mutations — selection-only
    /// changes, dialog-preview re-apply, live drag, and test setup (OP_LOG.md
    /// §7/§8). Same effect as ``setDocument(_:)`` but the distinct name is what
    /// lets the live `isInTxn` guard in ``setDocument(_:)`` tell "deliberately
    /// not undoable" from "forgot to open a transaction": this path never
    /// asserts. Every caller states WHY the write is deliberately not undoable
    /// via `intent` (see ``NonUndoableIntent`` for the frozen variant list and
    /// the call-site census). Mirrors the Rust `set_document_unbracketed`
    /// (whose `TestOnly` / `Selection` intents additionally carry debug-only
    /// teeth; in Swift the `.testOnly` seclusion is compile-time — the
    /// `setDocumentForTest` helper lives in the test target).
    ///
    /// Every selection the artist makes is written here, so here it is made
    /// `outermost` (LAYER_STRUCTURE.md §16.4), whoever built it.
    public func setDocumentUnbracketed(_ doc: Document, intent: NonUndoableIntent) {
        var doc = doc
        // Selection teeth (Arc 1 FA): a `.selection` write may change ONLY the
        // `selection` field. `assert` runs in debug/test builds (like the
        // bracket guard in `setDocument` and the id-index gate) and is stripped
        // under `-O`, so a misclassified call site — one that drops artboards /
        // setup / prefs, or sneaks a content edit through the selection channel
        // — fails the suite instead of silently landing an unjournaled
        // non-selection change. Mirrors the Rust `NonUndoableIntent::Selection`
        // teeth in `set_document_unbracketed` (model.rs). The `.testOnly`
        // seclusion stays compile-time (the `setDocumentForTest` helper lives
        // in the test target), so it needs no runtime teeth here.
        if case .selection = intent {
            assert(differsOnlyInSelection(document, doc),
                "NonUndoableIntent.selection write differs from the old " +
                "document outside selection state: reclassify the intent (or " +
                "bracket the edit) instead of widening Selection.")
            doc = doc.replacing(selection: outermost(doc.selection))
            if !inTxn && doc.selection != document.selection { selectedSinceCommit = true }
        }
        document = doc
    }
    /// Monotonic modification generation (Phase 4c). Bumped in the `document`
    /// `didSet` chokepoint, so every document replacement advances it. Read at
    /// the paint entry to epoch the reference-geometry recompute cache (cleared
    /// whenever it changes). Mirrors Rust's `Model.generation`.
    public private(set) var generation: UInt64 = 0
    /// Persistent id->element index paired with `document`
    /// (REFERENCE_GRAPH.md §2.4 Phase 4b). A pure function of `document`
    /// (always equal to `rebuildIdIndex(document)`; checked by the
    /// `assert` gate in `refreshIdIndex`), so it is never serialized and
    /// never part of Document equality. Stored here, alongside the snapshot,
    /// so paint reads it without rebuilding and undo carries it in O(1)
    /// (TreeDictionary structure sharing — the undo/redo stacks pair each
    /// Document with its index for the same reason). Mirrors Rust's
    /// `Model.id_index`.
    public private(set) var idIndex: IdIndex
    /// Set by undo/redo to the snapshot-carried index just before the paired
    /// document assignment, so the setter's `didSet` adopts it in O(1) rather
    /// than rebuilding from scratch. nil for all other writes.
    private var restoringIndex: IdIndex? = nil
    /// Transient remaps carried into `document.didSet` by `editDocument(_:remap:)`,
    /// `undo()`, `redo()`, and `abortTxn()`.
    private var activeRemaps: [PathRemap]? = nil
    @Published public var filename: String
    @Published public var defaultFill: Fill? = nil
    @Published public var defaultStroke: Stroke? = Stroke(color: .black)
    /// The app-level default-paint tier this model reads and writes. Owned by
    /// ``WorkspaceState``, which installs its own instance into every canvas it
    /// adopts, so the tier is ONE thing above all canvases (Rust's `AppState`
    /// above its tabs) rather than one per document — COLORTIERS. A model
    /// built outside the workspace keeps the fresh instance ``AppDefaults``
    /// seeds white / black, which is also what a cold launch shows.
    ///
    /// Not `@Published`: it is a plumbing reference, swapped once at adoption
    /// time. The VALUES it carries publish through ``appDefaultFill`` /
    /// ``appDefaultStroke`` below.
    public var appDefaults = AppDefaults()

    /// App-global editable swatch libraries — the twin of jas_dioxus's
    /// `AppState.swatch_libraries`. Carried here, like `appDefaults`, so
    /// `SwatchesPanel.dispatch(model:)` and `buildPanelCtx(model:)` — which
    /// only ever receive a Model — can reach it. Not `@Published`: a plumbing
    /// reference swapped once at adoption time, exactly as `appDefaults` is.
    public var swatchLibraries = AppSwatchLibraries()
    /// App-global editable gradient libraries (``AppGradientLibraries``),
    /// carried and adopted exactly as ``swatchLibraries`` is.
    public var gradientLibraries = AppGradientLibraries()
    /// The APP-level default fill / stroke — the tier BELOW ``defaultFill`` /
    /// ``defaultStroke``, which are per-document (Rust's `Model.default_fill`,
    /// seeded `nil` / black, exactly as above). Mirrors Rust's
    /// `AppState.app_default_fill` / `app_default_stroke`, seeded WHITE / black
    /// there and here. The storage lives in ``appDefaults`` (above the
    /// canvases); these are the model-side window onto it, so every existing
    /// reader and writer keeps working and a File > New carries the value
    /// forward.
    ///
    /// The reason it exists: ``liveFillStrokeValues``'s no-selection arm reads
    /// `tab tier ?? app tier`, mirroring Rust's `.or(st.app_default_fill)`, and
    /// that is what makes a FRESH launch with an empty canvas publish
    /// `"#ffffff"` rather than null. Without the tier, `state.fill_color == null`
    /// was true at launch and the Color panel opened with its fifteen sliders,
    /// hex field and colour bar DISABLED and Invert / Complement greyed, while
    /// Rust opened them live (CPTRIAGE).
    ///
    /// One more function reads it directly, added when the reader it serves
    /// was caught answering the tier question its own way (COLORTIERS):
    /// ``resolveActivePaintColor`` (the Color panel's slider display, its
    /// channel-write path and its mode-switch seed). A second,
    /// `activeDefaultPaintColor`, served the panel menu's Invert / Complement
    /// until row 399 moved them to their actions' YAML, which reads the
    /// selection first; it was deleted then. The dialog seeds reach it indirectly, through
    /// ``colorPickerSeedContext`` → ``dialogStateScope``.
    ///
    /// Every reader consults it only after the DOCUMENT-owned tiers have yielded
    /// nothing — which is not the same as "only when the tab tier is nil":
    /// ``resolveActivePaintColor`` falls through to it for an explicit
    /// `Uniform(None)` selection as well, matching Rust's `and_then` → `or_else`
    /// chain. That gives its writers a simple law: a writer that sets the tab tier to a COLOUR need
    /// not touch this (the tab tier wins), but a writer that CLEARS the tab tier
    /// must clear this too, or the paint the user just cleared reads back as the
    /// seed. The two YAML colour routes do exactly that
    /// (``applyActiveColorWrite``, which `set_active_color_none`'s YAML reaches
    /// too since row 403 retired its native arm), matching the Rust `fill_color` / `stroke_color`
    /// arms of `set_app_state_field`; so does
    /// ``ColorPanel/setActiveColor(_:model:)``, which writes this tier on every
    /// terminal commit exactly as Rust's `set_active_color` does — while the
    /// LIVE arm leaves it alone, as `set_active_color_live` does. The None buttons
    /// and the swap are the workspace's actions in both ports, so they write
    /// both tiers too (COLOR_TESTS.md has the native ones that did not).
    ///
    /// The setters announce through ``objectWillChange`` so a write re-renders
    /// the observing views exactly as the former `@Published` storage did.
    public var appDefaultFill: Fill? {
        get { appDefaults.fill }
        set { objectWillChange.send(); appDefaults.fill = newValue }
    }
    public var appDefaultStroke: Stroke? {
        get { appDefaults.stroke }
        set { objectWillChange.send(); appDefaults.stroke = newValue }
    }
    @Published public var fillOnTop: Bool = true
    /// Per-document list of recently committed colors (hex strings, no #), newest first. Max 10.
    @Published public var recentColors: [String] = []
    /// Shared StateStore for panel-scoped state. Panels call
    /// `initPanel` on first render and `setPanel` on every widget
    /// write; the store survives across re-renders so edits persist.
    /// A panel-state mutation bumps `panelStateVersion` so SwiftUI
    /// re-renders the bound views. It starts from the bundle's `state`
    /// defaults, as the reference's and the engine's stores do, so an
    /// `init:` reading `state.<key>` sees the declared default, not null.
    public let stateStore: StateStore = {
        let store = StateStore(defaults: WorkspaceData.load()?.stateDefaults())
        // The bundle's brush libraries, as the engine's
        // `panel_scope::seed_library_data` seeds them: the library effects
        // (Brush Options, Duplicate, Delete) write here and the canvas brush
        // registry reads here. Swatches live in `swatchLibraries` instead.
        // The user's saved libraries shadow the bundle's by slug, and the
        // app's writer drains Save Brush Library (``BrushLibraryStore``); both
        // only when the app installed a live store, never under test.
        // A workspace replaces this seed with its app-global tier at adoption
        // (``AppBrushLibraries``, STATUS-jas row 59).
        if WorkspaceData.load()?.brushLibraries() != nil {
            store.setDataPath("brush_libraries", AppBrushLibraries.shippedSeed())
        }
        store.pendingWriteSink = BrushLibraryStore.live?.sink
        return store
    }()
    /// Mirror hook for ``state.active_tool`` writes that originate in
    /// YAML effects (the tool-alternates flyout's ``set: { active_tool }``).
    /// ContentView installs this so a flyout pick switches the live
    /// canvas tool (its ``currentTool`` @State), unifying the bundle's
    /// string-keyed active-tool state with the native ``Tool`` binding.
    /// Fired by the ``apply_active_tool`` platform effect after the
    /// store write lands. Not @Published — it is an imperative callback,
    /// not view state.
    public var onActiveToolChange: ((String) -> Void)?
    @Published public var panelStateVersion: Int = 0
    /// A keyboard-initiated tool-selection request (a shortcut, or the
    /// Space→Hand pass-through). Unlike a YAML store write (whose toolbar
    /// re-render goes through stateStore.get + panelStateVersion) or an
    /// AppKit @Binding write from the canvas responder, this is a RELIABLE
    /// @Published channel the toolbar view observes via `.onChange` to set
    /// its `currentTool` @State — a @Published mutation always re-renders
    /// the @ObservedObject view and re-checks `.onChange`. `currentTool`
    /// then drives both the canvas (updateNSView) and the grid
    /// (buildToolbarContext). `seq` increments per request so re-requesting
    /// the SAME tool id still fires `.onChange`.
    public struct ToolRequest: Equatable {
        public let id: String
        public let seq: Int
    }
    @Published public var toolRequest: ToolRequest? = nil
    private var toolRequestSeq: Int = 0
    /// Request a tool by its active_tool routing id from a keyboard path.
    public func requestTool(_ id: String) {
        toolRequestSeq += 1
        toolRequest = ToolRequest(id: id, seq: toolRequestSeq)
    }
    /// Stack of isolated container paths for the Layers panel. Each entry
    /// is a top-level path [Int]. Written by enter/exit_isolation_mode
    /// actions via YAML dispatch (see LayersPanel.dispatchYamlAction).
    @Published public var layersIsolationStack: [[Int]] = []
    /// Mask-editing mode state. ``.content`` is the default (drawing
    /// tools add to the selected layer); ``.mask(path)`` switches
    /// the editing target to ``element.mask.subtree`` at ``path``.
    /// Flipped by clicking the Opacity panel's OPACITY_PREVIEW or
    /// MASK_PREVIEW. OPACITY.md §Preview interactions.
    @Published public var editingTarget: EditingTarget = .content

    /// The frame in which the canvas shows the mask of the element at `path`:
    /// that of the drawing, and none while the mask is isolated, which is
    /// painted under its own transform alone (CANVAS.md, *A mask isolated*).
    /// Mirrors Rust `seen_mask_frame`.
    func seenMaskFrame(_ path: ElementPath) -> Transform? {
        maskIsolationPath == path ? nil : document.maskFrame(path)
    }

    /// Whether a drawing tool has nowhere to draw: the active layer refuses it,
    /// and no mask is being edited, which would take it instead (one whose
    /// subtree is no container takes nothing).
    public var drawingRefused: Bool {
        if case .mask(let path) = editingTarget {
            switch document.tryGetElement(path)?.mask?.subtreeElement {
            case .group?, .layer?: return false
            default: break
            }
        }
        return document.activeLayerRefusesDrawing
    }
    /// Mask-isolation path. When non-nil, the canvas renders only
    /// the mask subtree of the element at this path, hiding
    /// everything else. Entered by Alt/Option-clicking MASK_PREVIEW;
    /// exited by Alt-clicking MASK_PREVIEW again (or Escape in a
    /// future increment). OPACITY.md §Preview interactions.
    @Published public var maskIsolationPath: [Int]? = nil
    /// Per-document view state (per ZOOM_TOOL.md §State persistence).
    /// Persists across tab switches within a session; reset to
    /// defaults on document open. Not serialized to disk in Phase 1.
    @Published public var zoomLevel: Double = 1.0
    @Published public var viewOffsetX: Double = 0.0
    @Published public var viewOffsetY: Double = 0.0
    /// Canvas viewport dimensions in screen-space pixels. Updated by
    /// the canvas widget on layout / resize. Read by doc.zoom.fit_*
    /// effects to compute the new zoom factor that fits a rect into
    /// the visible canvas area. Defaults match
    /// workspace/layout.yaml's canvas_pane default_position.
    @Published public var viewportW: Double = 888.0
    /// Smart Snapping as it is at this moment: none while it is off or its key
    /// is held. The canvas says it before each event of the pointer
    /// (`Snapping.now`); without a canvas nothing catches. Nothing draws by it.
    var snapping: Snapping?
    @Published public var viewportH: Double = 900.0
    /// True where a step of the view may glide: a window shows this model and
    /// the system does not ask for less motion. The canvas says so.
    public var mayGlide = false
    /// The step that is gliding (`ViewGlide.swift`); `zoomLevel` and the
    /// offsets hold what is shown.
    var glide: ViewGlide?
    /// Live reference to the active in-place text-editing session, if
    /// any. TypeTool and TypeOnPathTool publish their session here
    /// while editing so the Character-panel write pipeline can route
    /// panel writes to the session's next-typed-character state when a
    /// bare caret is placed. Set by ``beginTyping(_:)``, cleared by
    /// ``endTyping()``. Published: the Edit menu shows this session's Undo and
    /// Redo, and an Escape after the last letter changes nothing else.
    @Published public var currentEditSession: TextEditSession? = nil
    /// The session's own change is being written (``typingEvent(_:)``).
    private var typingWrites = false
    public private(set) var savedDocument: Document
    private var listeners: [(Document) -> Void] = []
    /// Undo/redo stacks pair each Document with its id->element index so
    /// undo/redo restore the index in O(1) without a rebuild (TreeDictionary
    /// copy is O(1) structure sharing). Mirrors Rust's `Vec<Checkpoint>`.
    private var undoStack: [Checkpoint] = []
    private var redoStack: [Checkpoint] = []
    private let maxUndo = 100

    /// THE PASTE RUN (`workspace/actions.yaml` paste). `nil` until the first
    /// paste of this session.
    ///
    /// It lives HERE — on the Model — and not in `Document`, and not in app
    /// state. `Model` is per-document in both active ports, so the run is
    /// per-document for free: pasting the same clipboard into a second open
    /// document starts at the base step there rather than continuing another
    /// document's run. It is never serialized by any codec, so it does not
    /// survive a save — a reopened file has no live clipboard relationship, and
    /// a paste offset remembered from a previous session would be a lie. And it
    /// is NOT a `Document` field because `Document` is a value type that many
    /// sites in Sources rebuild field by field: a new field there is dropped
    /// silently at every one of them, which is exactly the copy-site omission
    /// class (EDIT_SEMANTICS_FREEZE.md 3.1). `Model` is a class with one
    /// instance per document and no copy sites at all.
    ///
    /// Undoability is bought EXPLICITLY instead, by carrying it on
    /// ``Checkpoint`` — the half of "document state" worth having, without the
    /// half (persistence) that would be wrong.
    private var pasteRunState: PasteRun?

    /// Capture the current (document, index, paste run) as one ``Checkpoint``.
    /// THE ONLY place a checkpoint is built, so a future field that must ride
    /// undo is added in exactly one spot — and, being a named struct, cannot be
    /// dropped by a destructuring caller. Mirrors Rust `Model::checkpoint`.
    private func checkpoint() -> Checkpoint {
        Checkpoint(doc: document, index: idIndex, pasteRun: pasteRunState)
    }

    /// The effective offset for a paste of `payload` whose BASE STEP is `base`
    /// (`workspace/actions.yaml` paste). The Nth consecutive paste of one
    /// payload travels `N * base`.
    ///
    /// `base == 0.0` is `paste_in_place`, which is ruled to apply no offset and
    /// to stay OUTSIDE the run: its copy lands on the source, which is not a run
    /// slot, so it neither advances the run nor restarts it.
    ///
    /// Paired with ``advancePasteRun(_:base:)``, which must be called with the
    /// same `payload` and `base` after the write lands. The two together are the
    /// ONLY places the run moves, in either port. Mirrors Rust
    /// `Model::paste_run_offset`.
    public func pasteRunOffset(for payload: String, base: Double) -> Double {
        if base == 0.0 { return 0.0 }
        return base * Double(pasteRunCount(for: payload) + 1)
    }

    /// How many consecutive offset pastes of `payload` have already landed — 0
    /// when the run is empty or is counting something else, which is the reset
    /// rule in one expression: the run is keyed to WHAT is pasted. Mirrors Rust
    /// `Model::paste_run_count_for`.
    public func pasteRunCount(for payload: String) -> UInt32 {
        guard let r = pasteRunState, r.payload == payload else { return 0 }
        return r.count
    }

    /// Record that a paste of `payload` landed. Called ONLY after a paste that
    /// actually changed the document — a paste that lands nothing must not
    /// advance the run — and only for a paste that applied an offset, since
    /// `paste_in_place` (`base == 0.0`) does not participate. Mirrors Rust
    /// `Model::advance_paste_run`.
    public func advancePasteRun(_ payload: String, base: Double) {
        if base == 0.0 { return }
        pasteRunState = PasteRun(payload: payload, count: pasteRunCount(for: payload) + 1)
    }

    // MARK: - Transaction journal (OP_LOG.md Increment 2, full journal)
    //
    // The journal-head cursor + the typed Transaction journal, layered on the
    // snapshot stacks (which remain the undo/redo mechanism — OP_LOG.md §4).
    // `snapshot()` (the production undoable-edit boundary) advances the cursor
    // but records NO Transaction; `beginTxn`/`commitTxn` build the typed journal
    // (the op-apply / harness path). Both advance `journalHead`; a given flow
    // uses one path or the other.

    /// The journal cursor — the count of transactions currently applied
    /// (0...op_journal length). NOT a high-water mark: `commitTxn` truncates the
    /// journal here and appends (a new edit after undo drops the redo tail);
    /// `undo` decrements it, `redo` increments it. `snapshot()` increments it
    /// (an uncapped count of undoable edits, unlike the MAX_UNDO-capped stack).
    /// Mirrors Rust's `journal_head`.
    private var journalHead: Int = 0
    /// The `journalHead` whose document the file holds, so that undo back to
    /// the saved point reads as not-modified (OP_LOG.md §5/§9). `nil` when no
    /// state that undo or redo can reach is the file's: a new edit cut off the
    /// saved step, or the document was never saved as it is (``markUnsaved()``).
    /// Mirrors Rust's `saved_journal_head`.
    private var savedJournalHead: Int? = 0
    /// The ordered Transaction journal (OP_LOG.md §5). The legible / replayable /
    /// mergeable artifact. Mirrors Rust's `op_journal`.
    private var opJournal: [Transaction] = []
    /// The transaction being accumulated between `beginTxn` and `commitTxn`.
    private var pendingTxn: PendingTxn? = nil
    /// The pointer gesture in flight, if any.
    private var gesture: Gesture? = nil
    /// Another selection was made since the last commit, so the next move is not
    /// more of the same one (`actions.yaml` `nudge_selection`).
    private var selectedSinceCommit = false
    /// True while an undoable transaction is open (OP_LOG.md Increment 1).
    private var inTxn: Bool = false

    /// The document as it was when the open transaction began; the document
    /// itself when none is open. Mirrors Rust `document_before_txn`.
    var documentBeforeTxn: Document { inTxn ? undoStack.last?.doc ?? document : document }

    /// Deterministic txn-id counter: txn-0, txn-1, … (OP_LOG.md §7), the same
    /// discipline element ids use, so the journal file is byte-shareable across
    /// apps. Mirrors Rust's `next_txn_counter`.
    private var nextTxnCounter: UInt64 = 0
    /// OP_LOG.md Increment 3a: named version points (VISION.md §6.9). Each labels
    /// a journal cursor position and stores the document + paired index at that
    /// point, so ``restoreVersion(_:)`` is O(1) and sound even though production
    /// transactions are opaque (no op replay needed). The label is also written
    /// onto the journal's transaction at that head (the `label` field reserved in
    /// Increment 2) so it serializes into the journal artifact. Mirrors Rust's
    /// `versions`.
    private var versionsStore: [Version] = []

    /// True if the document has unsaved committed edits. The unified OP_LOG.md
    /// §5/§9 semantics: the cursor is not at the saved point, the journal CURSOR
    /// rather than a document-identity compare — so an undo back to the saved
    /// point reads as not-modified, and a non-undoable selection-only write that
    /// does not snapshot does not mark the document modified. What a drag or a
    /// typing session has changed counts before it ends: closing the document
    /// then would lose it (row 531). Mirrors Rust's `is_modified`.
    public var isModified: Bool { journalHead != savedJournalHead || hasOpenEdits }

    /// `active_document.has_filename` (`runtime_contexts.yaml`): the document has
    /// been saved to a file. `Untitled-N` is the name until then, and the empty
    /// name is that of no document at all. Mirrors Rust's `has_filename`.
    public var hasFilename: Bool { !filename.isEmpty && !filename.hasPrefix("Untitled-") }

    public init(document: Document = Document(), filename: String? = nil) {
        // Build the companion index BEFORE assigning `document`, because the
        // setter's `didSet` reads `idIndex`/`restoringIndex` (both must be
        // initialized first). The didSet then rebuilds it from `document`, so
        // the stored value equals a fresh rebuild from the first observable
        // point. Mirrors Rust building the index in `Model::new`.
        self.idIndex = rebuildIdIndex(document)
        self.document = document
        self.savedDocument = document
        self.filename = filename ?? freshFilename()
        // NOTE: the view starts at the IDENTITY transform (zoom 1, offset 0) —
        // `Model.init` does NOT center. This matches the cross-app convention
        // (Rust `Model::new` / OCaml / Python all build an identity-view model)
        // so a bare Model is screen==doc for the gesture / action / artboard
        // test seams. View centering on document-open (ZOOM_TOOL.md
        // §Document-open) happens at the canvas/app layer instead, like Rust's
        // TabState: `WorkspaceState.addCanvas` + `Session` restore center with
        // the default viewport, and `CanvasSubwindow`'s first draw re-centers
        // with the real viewport (before it renders any layer, so no flash).
    }

    /// Center the canvas view on the current artboard using the
    /// stored viewportW / viewportH. If the artboard fits at the
    /// current zoom, set pan to center it; otherwise fall through to
    /// `fit_active_artboard` semantics (which DOES write zoomLevel).
    /// Per ZOOM_TOOL.md §Document-open behavior.
    ///
    /// `artboardsPanelSelection` is the Artboards panel's selected ids — what
    /// `active_document.current_artboard` resolves against (ARTBOARDS.md
    /// §Selection semantics). It is a REQUIRED parameter rather than a
    /// defaulted one: this method used to reach for `document.artboards.first`,
    /// which is the same answer only while nothing is panel-selected, and a
    /// default would let a call site silently keep the old behaviour. Callers
    /// read it with `artboardsPanelSelectionIds(model)`; pass `[]` only where
    /// there genuinely is no panel yet.
    ///
    /// NO LOCAL COPIES OF THE VIEWPORT PREFERENCES. The fit branch delegates to
    /// `fitRectIntoViewport` — the same primitive `doc.zoom.fit_rect` and
    /// `fit_active_artboard` run — which reads `min_zoom` / `max_zoom` from the
    /// workspace, and takes its padding from `fit_padding_px`. It previously
    /// carried `let pad = 20.0` and `min(max(zFit, 0.1), 64.0)`: literal copies
    /// that agreed with `workspace/preferences.yaml` only because the shipped
    /// values happen to be those numbers. Mirrors Rust
    /// `Model::center_view_on_current_artboard`.
    public func centerViewOnCurrentArtboard(artboardsPanelSelection: [String]) {
        guard let ab = currentArtboard(document.artboards,
                                       selection: artboardsPanelSelection)
        else { return }
        guard viewportW > 0, viewportH > 0 else { return }
        let abW = Double(ab.width)
        let abH = Double(ab.height)
        let abX = Double(ab.x)
        let abY = Double(ab.y)
        let fits = abW * zoomLevel <= viewportW
            && abH * zoomLevel <= viewportH
        if fits {
            viewOffsetX = viewportW / 2.0 - (abX + abW / 2.0) * zoomLevel
            viewOffsetY = viewportH / 2.0 - (abY + abH / 2.0) * zoomLevel
        } else {
            fitRectIntoViewport(
                model: self, x: abX, y: abY, w: abW, h: abH,
                padding: readPrefNumber("fit_padding_px", default: 20.0))
        }
    }

    /// Record the current state as the file's. The file holds what an open drag
    /// or typing session has done so far, so that is committed first and the
    /// baseline is after it. Mirrors Rust's `mark_saved`.
    public func markSaved() {
        settle()
        // OP_LOG.md §9: record the current journal cursor as the on-disk
        // baseline, after which `isModified` returns false until the next
        // committed edit (or until undo/redo move the cursor off this point).
        savedJournalHead = journalHead
        savedDocument = document
        objectWillChange.send()
    }

    /// Say that no file holds this document: it is modified, whatever is undone
    /// or redone, until the next ``markSaved()``. For a drawing that comes back
    /// from the last session with its changes still unsaved. Mirrors Rust's
    /// `mark_unsaved`.
    public func markUnsaved() {
        savedJournalHead = nil
        objectWillChange.send()
    }

    /// Call before the undone steps are dropped. When the saved state was among
    /// them nothing leads back to it, though the count of steps will be the
    /// same again.
    private func forgetSavedPointAhead() {
        if let saved = savedJournalHead, saved > journalHead { savedJournalHead = nil }
    }

    // The six View verbs (zoom in / out / actual size, fit active artboard /
    // all artboards / in window) used to live here as native methods with
    // Swift-side copies of zoom_step 1.2, min / max zoom 0.1 / 64.0 and fit
    // padding 20.0, plus `document.artboards.first` where the workspace says
    // `active_document.current_artboard`, plus a `w > 0` guard that made Fit in
    // Window a no-op on an empty document instead of the spec's 100%-centred.
    // They are DELETED: every user path now dispatches the YAML action through
    // ``ViewActions``, which is what the action corpus gates (RULED 2026-07-27,
    // transcripts/ZOOM_TOOL.md, "Swift's MENU AND KEYBOARD must route through
    // the YAML pipeline"). `viewVerbsHaveNoNativeReimplementation` keeps them
    // from coming back by name.

    public func onDocumentChanged(_ callback: @escaping (Document) -> Void) {
        listeners.append(callback)
    }

    public func snapshot() {
        // Pair the index with the document on the stack so undo/redo restore
        // it in O(1) without a rebuild (TreeDictionary copy is O(1) structure
        // sharing). Mirrors Rust `snapshot` pushing its `checkpoint()`.
        undoStack.append(editCheckpoint())
        if undoStack.count > maxUndo {
            undoStack.removeFirst()
        }
        redoStack.removeAll()
        forgetSavedPointAhead()
        // Advance the journal cursor: one undoable edit (OP_LOG.md §5). The
        // counter is uncapped, unlike the MAX_UNDO-capped stack, so isModified
        // stays correct past the cap. snapshot() is the production boundary —
        // it advances the cursor but records NO Transaction (production edits
        // are opaque), matching Rust.
        journalHead += 1
    }

    /// Rebuild the id->element index from the current document and assert it
    /// equals a from-scratch rebuild. Called from the `document` `didSet`
    /// chokepoint (every non-undo/redo write). The `assert` is the trust gate
    /// (REFERENCE_GRAPH.md §2.3): active in debug — the whole test suite runs
    /// in debug — so it proves the stored index always matches a fresh
    /// rebuild, with zero release-build cost. Mirrors Rust's
    /// `refresh_id_index` + `debug_assert!`.
    private func refreshIdIndex() {
        idIndex = rebuildIdIndex(document)
        assert(idIndex == rebuildIdIndex(document),
               "id index diverged from rebuild after refresh")
    }

    /// Out-of-band document snapshot used by dialog Preview flows
    /// (Scale Options, Rotate Options, Shear Options). Captured at
    /// dialog open, restored on Cancel, cleared on OK. Distinct
    /// from the undo stack so preview-driven applies do not
    /// pollute undo history. See SCALE_TOOL.md §Preview.
    private var previewDocSnapshot: Document?
    /// The selection as it stood before a selection tool's press changed it
    /// (`doc.selection.capture`), for the Escape that takes the gesture back.
    /// Mirrors Rust's `kept_selection`.
    private var keptSelection: Selection?
    /// The document as it stood when a live drag began: taken by
    /// ``beginLiveGesture()`` at the gesture's first tick, pushed by the next checkpoint (a
    /// transaction or a `snapshot`) in place of the current document, so the
    /// release's commit undoes to before the drag, not to its last tick; and
    /// dropped by undo and redo. Mirrors Rust `Model.live_baseline`.
    private var liveBaseline: Checkpoint?

    /// Begin (or continue) a live drag that takes no checkpoint of its own at
    /// its start: keep the document as it is now, unless a baseline is
    /// already pending, so the drag's commit undoes to here. The colour
    /// picker's per-tick writes call it (`mapSelectionFillLive`). A drag whose
    /// commit first restores the document it started from, as the artboard
    /// tool's does, must NOT: its undo step is already the right one, and a
    /// baseline left pending would be spent by the NEXT edit, undoing that
    /// edit back past the drag. Mirrors Rust `begin_live_gesture`.
    public func beginLiveGesture() {
        if liveBaseline == nil { liveBaseline = checkpoint() }
    }

    /// The checkpoint an EDIT pushes: the live drag's baseline when one is
    /// pending (consumed here), otherwise the current document. Mirrors Rust
    /// `edit_checkpoint`.
    private func editCheckpoint() -> Checkpoint {
        defer { liveBaseline = nil }
        return liveBaseline ?? checkpoint()
    }

    // MARK: - Agent proposals (docs/AGENT_API.md, OP_LOG.md §8 item 4)

    /// The one pending agent proposal, if any. While set, `document` shows the
    /// proposal applied (a preview) and the proposal holds the document as it
    /// was before; it is in no transaction. Mirrors Rust's `pending_proposal`.
    private var pendingProposal: Proposal?

    /// Show `ops` applied as a PREVIEW, journaling nothing (run once through an
    /// aborted transaction, which validates them and yields the preview).
    /// Returns a refusal, or nil on success. Mirrors Rust's `propose`.
    @discardableResult
    public func propose(id: String, actor: String, name: String,
                        ops: [[String: Any]]) -> ProposalRefusal? {
        if let p = pendingProposal { return .anotherPending(p.id) }
        if openTxn != nil { return .transactionOpen }
        let held = document
        let controller = Controller(model: self)
        beginTxn()
        for op in ops {
            if let err = opApply(self, controller, op) {
                abortTxn()
                return .opFailed(String(describing: err))
            }
        }
        let previewed = document
        abortTxn()
        setDocumentUnbracketed(previewed, intent: .previewReapply)
        pendingProposal = Proposal(id: id, actor: actor, name: name, ops: ops, held: held)
        return nil
    }

    /// Land the pending proposal `id` as ONE transaction named for it and
    /// attributed to its actor. Mirrors Rust's `accept_proposal`.
    @discardableResult
    public func acceptProposal(_ id: String) -> ProposalRefusal? {
        guard let p = takeProposal(id) else { return .notPending(id) }
        setDocumentUnbracketed(p.held, intent: .previewReapply)
        let controller = Controller(model: self)
        beginTxn()
        nameTxn(p.name)
        pendingTxn?.actor = p.actor
        for op in p.ops {
            if let err = opApply(self, controller, op) {
                // The same ops succeeded on the same document at propose time;
                // roll back rather than land half.
                abortTxn()
                return .opFailed(String(describing: err))
            }
        }
        commitTxn()
        return nil
    }

    /// Discard the pending proposal `id`, restoring the held document.
    @discardableResult
    public func rejectProposal(_ id: String) -> ProposalRefusal? {
        guard let p = takeProposal(id) else { return .notPending(id) }
        setDocumentUnbracketed(p.held, intent: .previewReapply)
        return nil
    }

    /// The id of the pending proposal, if any.
    public var pendingProposalId: String? { pendingProposal?.id }

    /// The pending proposal's name (the `propose` call's verb), which the
    /// accept bar shows (A4 (iv)(a)).
    public var pendingProposalName: String? { pendingProposal?.name }

    /// The document without the preview: the held document while a proposal
    /// is pending, else the live one. The journal replays to this.
    public var documentWithoutPreview: Document { pendingProposal?.held ?? document }

    private func takeProposal(_ id: String) -> Proposal? {
        guard let p = pendingProposal, p.id == id else { return nil }
        pendingProposal = nil
        return p
    }

    /// Called with the proposal's id whenever an ARTIST act withdraws it
    /// (undo, redo, or the start of any transaction): the one place
    /// withdrawal happens, so the agent API's session hears every edit the app
    /// makes without wrapping each entry point (A4 (iv)). Accept and reject do
    /// not call it; they are not withdrawals.
    public var onProposalWithdrawn: ((String) -> Void)?

    private func withdrawProposal() {
        guard let p = pendingProposal else { return }
        pendingProposal = nil
        setDocumentUnbracketed(p.held, intent: .previewReapply)
        onProposalWithdrawn?(p.id)
    }

    public func capturePreviewSnapshot() {
        previewDocSnapshot = document
        if let n = pendingTxn?.ops.count { pendingTxn?.opsAtPreview = n }
    }

    /// Back to the captured document. Inside the transaction that captured it,
    /// the ops run since are undone with the document, so they leave the record
    /// too and it still replays. Mirrors Rust's `restore_preview_snapshot`.
    public func restorePreviewSnapshot() {
        if let snap = previewDocSnapshot {
            document = snap
            if let p = pendingTxn, let n = p.opsAtPreview { pendingTxn?.ops.removeLast(p.ops.count - n) }
            notify()
            objectWillChange.send()
        }
    }

    public func clearPreviewSnapshot() {
        previewDocSnapshot = nil
    }

    public var hasPreviewSnapshot: Bool { previewDocSnapshot != nil }

    /// Keep the selection as it is now, for ``restoreSelection()``.
    public func captureSelection() {
        keptSelection = document.selection
    }

    /// Select again what ``captureSelection()`` kept, less any element that is
    /// no longer there. Used once: a second call does nothing. No undo step,
    /// as for every write that only selects. Mirrors Rust `restore_selection`.
    public func restoreSelection() {
        guard let kept = keptSelection else { return }
        keptSelection = nil
        let doc = document
        setDocumentUnbracketed(
            doc.replacing(selection: kept.filter { doc.tryGetElement($0.path) != nil }),
            intent: .selection)
    }

    public func undo() {
        // History navigation bypasses beginTxn, so it withdraws a pending
        // proposal itself (law `undo_withdraws`). Mirrors Rust.
        withdrawProposal()
        // History navigation ends any open edit context: what a drag or a
        // typing session has done so far becomes a step, and Undo takes back
        // that one. The drag itself is over then, though its button is down.
        // Mirrors Rust `undo`.
        settle()
        if gesture?.holds == true { gesture?.over = true }
        // History navigation abandons a live drag: its baseline describes a
        // document that is no longer the one being edited. Mirrors Rust.
        liveBaseline = nil
        guard let prev = undoStack.popLast() else { return }
        var redoChk = checkpoint()
        redoChk.remaps = prev.remaps
        redoStack.append(redoChk)
        // The paste run rides the checkpoint, so undoing a paste restores the
        // count that paste incremented: the next paste lands exactly where the
        // undone one did (undo-then-paste == redo), instead of skipping a slot
        // and leaving a hole the artist cannot fill. Mirrors Rust `undo`.
        pasteRunState = prev.pasteRun
        // Hand the snapshot-carried index to the setter so its didSet adopts
        // it in O(1) instead of rebuilding (Option B O(1) carry). The
        // refresh-path assert below confirms it still equals a fresh rebuild.
        restoringIndex = prev.index
        activeRemaps = prev.remaps.reversed().map { $0.inverse() }
        document = prev.doc
        assert(idIndex == rebuildIdIndex(document),
               "id index diverged from rebuild after undo")
        // Move the journal cursor back one transaction (OP_LOG.md §5). Only
        // when a checkpoint was actually popped, so a no-op undo at the stack
        // floor does not desync the cursor.
        if journalHead > 0 {
            journalHead -= 1
        }
    }

    public func redo() {
        withdrawProposal()
        settle()
        liveBaseline = nil
        guard let next = redoStack.popLast() else { return }
        var undoChk = checkpoint()
        undoChk.remaps = next.remaps
        undoStack.append(undoChk)
        // Mirror of undo: redo restores the run as it stood after the redone
        // transaction, so a further paste continues rather than re-landing.
        pasteRunState = next.pasteRun
        restoringIndex = next.index
        activeRemaps = next.remaps
        document = next.doc
        assert(idIndex == rebuildIdIndex(document),
               "id index diverged from rebuild after redo")
        // Advance the journal cursor one transaction (OP_LOG.md §5). On a
        // successful redo-stack pop the cursor always moves forward, including
        // the snapshot-driven flow (which advances the cursor without growing
        // the typed journal). Mirrors Python's unconditional redo increment.
        journalHead += 1
    }

    /// Whether there is a step to undo. An open transaction that has changed
    /// nothing yet is not one.
    public var canUndo: Bool { undoStack.count > (openTxn != nil && !hasOpenEdits ? 1 : 0) }
    public var canRedo: Bool { !redoStack.isEmpty && !hasOpenEdits }

    /// What the Edit menu's Undo and Redo can do NOW, the one answer the menus
    /// show: the typing session's history while text is being typed, because
    /// both commands are the session's then (TYPE_TOOL.md), else the
    /// document's. Rust `edit_history`.
    public var editHistory: (canUndo: Bool, canRedo: Bool) {
        if let s = currentEditSession { return (s.canUndo, s.canRedo) }
        return (canUndo, canRedo)
    }

    // MARK: - Transaction journal (OP_LOG.md Increment 2, full journal)
    //
    // beginTxn / commitTxn build the typed Transaction journal (the op-apply /
    // harness path). They sit alongside snapshot() (the production undoable-edit
    // boundary, which advances the journal cursor but records no Transaction).
    // record_op / name_txn populate the open transaction.

    /// The Transaction journal (OP_LOG.md §5). Test/inspection accessor.
    public var journal: [Transaction] { opJournal }

    /// The journal cursor — the number of transactions currently applied
    /// (0...journal length). Test/inspection accessor.
    public var journalHeadValue: Int { journalHead }

    /// True while an undoable transaction is open (between `beginTxn` and
    /// `commitTxn`). Lets a reentrant caller decide whether IT opened the
    /// transaction (and so should commit it) versus running nested inside an
    /// already-open one. Mirrors Rust's `in_txn`.
    public var isInTxn: Bool { inTxn }

    /// Open an undoable transaction: push the pre-edit checkpoint (the document
    /// and its paired index) onto the undo stack, exactly like ``snapshot()``
    /// but WITHOUT clearing the redo stack — the redo-clear happens at
    /// ``commitTxn()``, so a new edit clears redo only once the edit commits.
    /// Idempotent while a transaction is already open (a nested `beginTxn` is a
    /// no-op), so many edits can ride one checkpoint. Mirrors Rust's `begin_txn`.
    public func beginTxn() {
        if inTxn { return }
        settle()
        // An artist edit withdraws a pending proposal BEFORE its checkpoint is
        // taken (docs/AGENT_API.md §2: withdraw, never rebase). Mirrors Rust.
        withdrawProposal()
        undoStack.append(editCheckpoint())
        if undoStack.count > maxUndo {
            undoStack.removeFirst()
        }
        inTxn = true
        // Start accumulating the transaction (OP_LOG.md Increment 2). `ops` is
        // populated by the op-apply path; `genAtBegin` lets `commitTxn` detect
        // a zero-write no-op without serializing.
        pendingTxn = PendingTxn(genAtBegin: generation)
        // A transaction OPENED inside an action's batch takes the action's
        // name, by any bracket (rows 155, 415): ``editDocument(_:)``,
        // ``withTxn(_:)`` and a direct `beginTxn` all open here. Without it a
        // panel host's write through `withTxn` (the stroke setters) journaled
        // `name: nil`. Named at the open, so a body that names its transaction
        // itself (``nameTxn(_:)``) still wins.
        if let name = batchActionName { pendingTxn?.name = name }
    }

    // MARK: - Pointer gestures (row 526)
    //
    // ONE DRAG IS ONE UNDO STEP. A tool's handlers run one pointer event at a
    // time and each batch of effects commits what it opened, so without this a
    // drag that writes as it goes leaves a step per frame, and Escape has no
    // transaction to roll back. A gesture whose handler runs `doc.snapshot`
    // keeps that transaction to its end (workspace/tools/README.md, "A pointer
    // gesture is one transaction").
    //
    // Between two events it is PARKED: `inTxn` is false and the document is the
    // drag so far. Anything else that edits, undoes or saves then finds a
    // settled document: it commits the parked work as a step and goes first
    // (``settle()``), and the rest of the drag is a step after it. So a
    // release that never arrives cannot swallow later edits either. Mirrors
    // Rust's `begin_gesture` .. `settle`.

    /// A pointer gesture begins (a press). One still in flight, its release
    /// lost, ends here.
    public func beginGesture() {
        endGesture()
        gesture = Gesture()
    }

    /// The gesture ends (its release has run, or the tool is left): what it did
    /// is one undo step, and none when it changed nothing.
    public func endGesture() {
        settleParked()
        gesture = nil
    }

    /// Run one event of the gesture in flight, inside its transaction once
    /// `doc.snapshot` has opened one. With no gesture in flight, just `body`.
    public func gestureEvent(_ body: () -> Void) {
        guard let g = gesture, !inTxn else { return body() }
        if g.over {
            // Its handlers still run, for the tool's own state, and what they
            // write is taken back.
            beginTxn()
            body()
            abortTxn()
            return
        }
        gesture?.inEvent = true
        if let parked = g.parked {
            gesture?.parked = nil
            pendingTxn = parked
            inTxn = true
        } else if g.holds {
            // Something else ended it in the middle of the drag.
            snapshotTxn()
        }
        body()
        guard gesture != nil else { return }
        gesture?.inEvent = false
        if inTxn {
            gesture?.parked = pendingTxn
            pendingTxn = nil
            inTxn = false
        }
    }

    // MARK: - Typing (row 533)
    //
    // A typing session is one undo step, and it holds its transaction as a
    // pointer gesture does: parked between two letters. So a command that is
    // not the session's finds a settled document: the text typed so far is a
    // step, the command is the next one, and what is typed after it is another
    // (TYPE_TOOL.md, Other commands while typing). Mirrors Rust's
    // `begin_typing` .. `end_typing`.

    /// A session opens on the text at its path. One already open is over.
    public func beginTyping(_ session: TextEditSession) {
        currentEditSession?.isOpen = false
        currentEditSession?.sendKey = nil
        beginGesture()
        session.lettersChanged = { [weak self] in self?.panelStateVersion &+= 1 }
        currentEditSession = session
    }

    /// One change of the text being typed, by the session itself.
    public func typingEvent(_ body: () -> Void) {
        // Another tool's gesture ran between two letters and took the slot, or
        // Undo ended the one that held the letters so far.
        if gesture?.over ?? true { beginGesture() }
        // Its own write closes nothing.
        typingWrites = true
        defer { typingWrites = false }
        gestureEvent {
            beginTxn()
            body()
        }
    }

    /// The change that makes the document `doc`. One that changes nothing in
    /// the text (a Backspace before the first letter) is no edit. The session's
    /// own Undo may have changed even so (the same letters pasted over
    /// themselves), so the Edit menu is told.
    public func writeTyping(_ doc: Document) {
        if let s = currentEditSession, pathIsValid(document, s.path), pathIsValid(doc, s.path),
           document.getElement(s.path) == doc.getElement(s.path) {
            objectWillChange.send()
            return
        }
        typingEvent { setDocument(doc) }
    }

    /// The session ends: what was typed since the last step is one, and none
    /// when nothing was.
    public func endTyping() {
        endGesture()
        currentEditSession?.isOpen = false
        currentEditSession?.sendKey = nil
        currentEditSession = nil
    }

    /// Remap (or close when deleted, never clamp) `editingTarget`,
    /// `maskIsolationPath`, and the four Layers-panel path-keyed states
    /// (collapsed rows, inline rename target, isolation stack, and panel
    /// selection) across `remaps`. Mirrors Rust `apply_focus_remaps_and_watch`.
    private func applyFocusRemaps(_ old: Document, _ remaps: [PathRemap]) {
        _ = old
        func chain(_ path: ElementPath) -> ElementPath? {
            var cur: ElementPath? = path
            for rm in remaps {
                guard let c = cur else { return nil }
                cur = rm.mapPath(c)
            }
            return cur
        }
        if case .mask(let p) = editingTarget {
            if let np = chain(p), document.tryGetElement(np)?.mask != nil {
                editingTarget = .mask(np)
            } else {
                editingTarget = .content
            }
        }
        if let p = maskIsolationPath {
            if let np = chain(p), document.tryGetElement(np)?.mask != nil {
                maskIsolationPath = np
            } else {
                maskIsolationPath = nil
            }
        }
        if !remaps.isEmpty {
            let collapsed = layersCollapsedPaths(model: self)
            if !collapsed.isEmpty {
                let nextCollapsed = Set(collapsed.compactMap(chain))
                if nextCollapsed != collapsed {
                    setLayersCollapsedPaths(model: self, nextCollapsed)
                }
            }
            if let renaming = layersRenamingPath(model: self) {
                let nextRenaming = chain(renaming)
                if nextRenaming != renaming {
                    setLayersRenamingPath(model: self, nextRenaming)
                }
            }
            if !layersIsolationStack.isEmpty {
                var nextIso: [ElementPath] = []
                nextIso.reserveCapacity(layersIsolationStack.count)
                for p in layersIsolationStack {
                    guard let np = chain(p) else { break }
                    nextIso.append(np)
                }
                if nextIso != layersIsolationStack {
                    layersIsolationStack = nextIso
                }
            }
            let panelSel = layersPanelSelection(model: self)
            if !panelSel.isEmpty {
                var nextSel: [ElementPath] = []
                for p in panelSel {
                    if let np = chain(p), !nextSel.contains(np) {
                        nextSel.append(np)
                    }
                }
                if nextSel != panelSel {
                    setLayersPanelSelection(model: self, Set(nextSel))
                }
            }
        }
    }

    /// The typing law after a write that is not the session's own
    /// (TYPE_TOOL.md, Other commands while typing): typing goes on only while
    /// its text is there to type in, with the letters it had, the selection is
    /// the one it had (or the remapped selection across a structural edit), and
    /// the text is neither hidden nor locked. Rust `watch_typing_across`.
    private func watchTyping(_ old: Document, remaps: [PathRemap]?) {
        guard let s = currentEditSession, !typingWrites else { return }
        let oldPath = s.path
        let newPath: ElementPath
        if let rms = remaps {
            var cur = oldPath
            for rm in rms {
                guard let next = rm.mapPath(cur) else {
                    endTyping()
                    return
                }
                cur = next
            }
            newPath = cur
        } else {
            newPath = oldPath
        }
        func letters(_ doc: Document, _ path: ElementPath) -> String? {
            guard let el = doc.tryGetElement(path) else { return nil }
            switch el {
            case .text(let t): return t.content
            case .textPath(let t): return t.content
            default: return nil
            }
        }
        let selOk = (remaps != nil) || (document.selection == old.selection)
        if let now = letters(document, newPath), now == letters(old, oldPath), selOk,
           document.effectiveVisibility(newPath) != .invisible, !document.effectiveLocked(newPath) {
            s.path = newPath
            return
        }
        endTyping()
    }

    /// The effect `doc.snapshot`: open the transaction, and in a gesture's event
    /// hold it to the gesture's end.
    public func snapshotTxn() {
        beginTxn()
        if gesture?.inEvent == true {
            gesture?.holds = true
            pendingTxn?.held = true
        }
    }

    /// Whether the open transaction is a gesture's, and so not the running
    /// batch's to commit.
    public var txnIsHeld: Bool { pendingTxn?.held ?? false }

    /// The transaction not committed yet: the open one, or a gesture's between
    /// two of its events.
    private var openTxn: PendingTxn? { pendingTxn ?? gesture?.parked }

    /// Whether it has written.
    private var hasOpenEdits: Bool { openTxn.map { $0.genAtBegin != generation } ?? false }

    /// Commit it: what it has done so far is a step of its own.
    private func settle() {
        commitTxn()
        settleParked()
    }

    /// Commit what the gesture in flight has done so far.
    private func settleParked() {
        guard let parked = gesture?.parked else { return }
        gesture?.parked = nil
        pendingTxn = parked
        inTxn = true
        commitTxn()
    }

    /// Finalize the open transaction. No-op rule (OP_LOG.md §5/§9): a
    /// zero-net-change transaction is NOT journaled and its undo checkpoint is
    /// dropped (keeping the undo stack and the journal cursor in lock-step).
    /// Otherwise append one Transaction (deterministic txn-N id), truncating the
    /// journal's redo tail at `journalHead`, and clear redo. **No-op when no
    /// transaction is open**, so a caller that commits unconditionally at the end
    /// of a possibly-no-edit session does not spuriously clear redo. Mirrors
    /// Rust's `commit_txn`.
    /// Called once each time a transaction ends by commit, whichever of the
    /// commit's paths it takes (a no-op commit included: the listener compares
    /// what it cares about). The agent API's session reports a settled-document
    /// change to its client here, once per edit rather than once per write.
    public var onTransactionCommitted: (() -> Void)?

    /// Whether a transaction is open (read-only; `beginTxn` / `commitTxn` own it).
    public var isInTransaction: Bool { inTxn }

    public func commitTxn() {
        if !inTxn { return }
        inTxn = false
        defer { onTransactionCommitted?() }
        let pending = pendingTxn
        pendingTxn = nil

        // No-op rule (OP_LOG.md §5/§9). Fast path: if no write happened at all
        // (generation unchanged since the owning beginTxn) it is definitely a
        // no-op. Otherwise fall back to the canonical `documentToTestJson`
        // byte-compare against the checkpoint (the same canonicalization the
        // cross-language gate uses).
        //
        // CANONICALLY-INVISIBLE FIELDS (OP_LOG.md §9 Phase P6 follow-up):
        // `documentToTestJson` deliberately OMITS some authoritative fields —
        // notably the Path `strokeBrush` / `strokeBrushOverrides` brush bindings
        // — to keep the cross-language byte-gate compatible with legacy fixtures.
        // That makes the JSON compare BLIND to a transaction whose ONLY net
        // change is a brush edit (e.g. set_attr_on_selection fired on an
        // already-selected path, where the selection does not change), which
        // would otherwise be dropped here: neither journaled NOR given an undo
        // step. So when the JSON says "no change" we additionally compare the
        // authoritative element trees (`layers` + the `symbols` master store, the
        // only homes of brush-bearing Paths) via the derived `Equatable`, which
        // DOES see those fields. A transaction is a no-op only if BOTH the
        // canonical JSON and the structural compare agree it changed nothing; any
        // canonically-invisible field edit keeps it. Mirrors Rust
        // `Model::commit_txn`.
        let genAtBegin = pending?.genAtBegin ?? generation
        let checkpointDoc = undoStack.last?.doc
        let noNetChange = generation == genAtBegin
            || (checkpointDoc.map {
                documentToTestJson($0) == documentToTestJson(document)
                    && $0.layers == document.layers
                    && $0.symbols == document.symbols
                    // The JSON's six decimals hide a change of less than a
                    // millionth.
                    && $0.artboards == document.artboards
                    && $0.artboardOptions == document.artboardOptions
                    && $0.documentSetup == document.documentSetup
                    && $0.printPreferences == document.printPreferences
            } ?? false)
        if noNetChange {
            // Drop the no-op checkpoint; leave redo and the journal untouched.
            if !undoStack.isEmpty { undoStack.removeLast() }
            return
        }

        // A run of nudges is one step (``continueTipMove(_:)``). A gesture is
        // always a step of its own: its frames were one transaction already.
        if !(pending?.held ?? false) && continueTipMove(pending) { return }

        if !undoStack.isEmpty, let rms = pending?.remaps, !rms.isEmpty {
            undoStack[undoStack.count - 1].remaps = rms
        }
        // A real edit invalidates redo on BOTH representations: clear the redo
        // snapshot stack and truncate the journal's redo tail (the relocated
        // "new edit invalidates redo" semantics — OP_LOG.md §5).
        redoStack.removeAll()
        forgetSavedPointAhead()
        if journalHead < opJournal.count {
            opJournal.removeLast(opJournal.count - journalHead)
        }
        let parent = opJournal.last?.txnId
        let txn = Transaction(
            txnId: "txn-\(nextTxnCounter)",
            ops: pending?.ops ?? [],
            name: pending?.name,
            actor: pending?.actor ?? actorArtist,
            parent: parent,
            lamport: nextTxnCounter)
        nextTxnCounter += 1
        opJournal.append(txn)
        journalHead = opJournal.count
        selectedSinceCommit = false
    }

    /// Fold the transaction being committed into the journal's tip when it is
    /// more of the same move (OP_LOG.md §9, "coalescing"): consecutive nudges of
    /// one selection are one undo step (`actions.yaml` `nudge_selection`).
    /// Returns whether it did; the caller then appends nothing.
    ///
    /// It folds only when ALL of these hold:
    ///  - the cursor is at the tip: after an undo the tail is about to be cut;
    ///  - the tip is not what the file holds: the saved step stays as it was
    ///    saved, so that one undo leads back to it;
    ///  - nothing else was selected since the tip was committed. The ops' own
    ///    targets cannot say so: they are ids, and most shapes have none, so two
    ///    shapes' moves both record an empty list (row 526);
    ///  - the transaction is one move, under the tip's name;
    ///  - the move continues the tip's last op (``continueMove``).
    ///
    /// The tip keeps its own, earlier checkpoint. A run that comes back to it
    /// exactly is no edit: the tip and its step go too. Mirrors Rust's
    /// `continue_tip_move`.
    private func continueTipMove(_ pending: PendingTxn?) -> Bool {
        guard journalHead == opJournal.count, !selectedSinceCommit, savedJournalHead != journalHead,
              let pending, pending.ops.count == 1,
              let tip = opJournal.last, tip.name == pending.name, !tip.ops.isEmpty else { return false }
        let (t, o) = (opJournal.count - 1, tip.ops.count - 1)
        guard continueMove(&opJournal[t].ops[o], pending.ops[0]) else { return false }
        let moved = opJournal[t].ops[o].params
        let noDistance = ["dx", "dy"].allSatisfy { (jsonNumber(moved[$0]) ?? 0) == 0 }
        if !undoStack.isEmpty { undoStack.removeLast() }
        if noDistance, let c = undoStack.last,
           documentToTestJson(c.doc) == documentToTestJson(document),
           c.doc.layers == document.layers, c.doc.symbols == document.symbols {
            opJournal.removeLast()
            journalHead = opJournal.count
            undoStack.removeLast()
        }
        return true
    }

    /// Abandon the open transaction, rolling the document and index back to the
    /// pre-edit checkpoint and discarding it (no redo entry, no journal entry,
    /// no cursor move). A `beginTxn` immediately followed by `abortTxn` is a
    /// no-op. Mirrors Rust's `abort_txn`.
    public func abortTxn() {
        if !inTxn { return }
        inTxn = false
        let pendingRemaps = pendingTxn?.remaps ?? []
        pendingTxn = nil
        if let chk = undoStack.popLast() {
            restoringIndex = chk.index
            if !pendingRemaps.isEmpty {
                activeRemaps = pendingRemaps.reversed().map { $0.inverse() }
            }
            document = chk.doc
            // An abort rolls the paste run back with the document: the aborted
            // transaction's paste, if any, never happened.
            pasteRunState = chk.pasteRun
        }
        // A cancelled gesture holds nothing more: the rest of it is no edit.
        if gesture?.inEvent == true { gesture?.holds = false }
    }

    /// Run `body` inside a transaction: ``beginTxn()``, then `body()`, then
    /// ``commitTxn()``. The scoped one-shot form of the bracket. Mirrors Rust's
    /// `with_txn`.
    ///
    /// It commits only a transaction it OPENED, the ``editDocument(_:)`` shape
    /// (row 421). Reached while one is already open (an action's `snapshot`,
    /// an outer bracket), it joins it and leaves it open for its caller to
    /// commit. An unconditional commit here closed the caller's transaction, so
    /// the caller's next write journaled a second one: two undo steps for one
    /// bracket. `beginTxn` alone is idempotent; the commit is what must not be.
    public func withTxn(_ body: () -> Void) {
        let opened = !inTxn
        if opened { beginTxn() }
        body()
        if opened { commitTxn() }
    }

    /// Append a primitive op to the open transaction's record (OP_LOG.md §5):
    /// the op-apply path calls this as each op is applied, so ``commitTxn()``
    /// finalizes a transaction whose `ops` replay to the same document — the
    /// checkpoint_equivalence gate (§6). No-op when no transaction is open (an
    /// op applied outside any bracket is not journaled). Mirrors Rust's
    /// `record_op`.
    ///
    /// In a gesture's transaction a move that goes on with the last one is added
    /// to it, so a drag's record is one move however many frames it took.
    public func recordOp(_ op: PrimitiveOp) {
        guard let p = pendingTxn else { return }
        if p.held, p.ops.count > (p.opsAtPreview ?? 0), continueMove(&pendingTxn!.ops[p.ops.count - 1], op) { return }
        pendingTxn?.ops.append(op)
    }

    /// Set the open transaction's artist/AI-legible name. No-op when no
    /// transaction is open. Mirrors Rust's `name_txn`.
    public func nameTxn(_ name: String) {
        pendingTxn?.name = name
    }

    // MARK: - Versioning labels (OP_LOG.md Increment 3a / VISION.md §6.9)

    /// The named version points, in creation order. Test/inspection accessor.
    /// Mirrors Rust's `versions`.
    public var versions: [Version] { versionsStore }

    /// Mark the current document state as a named version point. Stores the
    /// document + paired index (so ``restoreVersion(_:)`` is O(1) and sound even
    /// though production transactions are opaque) and writes `label` onto the
    /// journal's transaction at the current head (the field reserved in
    /// Increment 2), so the label serializes into the journal artifact. Naming
    /// is idempotent: re-labeling an existing name re-points it here. Mirrors
    /// Rust's `label_version`.
    public func labelVersion(_ name: String) {
        settle()
        // Stamp the label onto the most-recent committed transaction, if any
        // (a version at the origin labels no transaction).
        if journalHead > 0, journalHead - 1 < opJournal.count {
            opJournal[journalHead - 1].label = name
        }
        let version = Version(
            label: name,
            journalHead: journalHead,
            document: document,
            idIndex: idIndex)
        if let i = versionsStore.firstIndex(where: { $0.label == name }) {
            versionsStore[i] = version
        } else {
            versionsStore.append(version)
        }
    }

    /// Restore the document to a named version. This is an ordinary undoable
    /// edit (one transaction "restore version N"), so it stays on the linear
    /// undo/redo timeline rather than jumping the cursor non-linearly; the
    /// no-op rule makes restoring to the already-current state a no-op. Returns
    /// false if no such version exists. Mirrors Rust's `restore_version`.
    ///
    /// It names only a transaction it opens (row 449), as ``withTxn(_:)``
    /// commits only one it opens: reached inside an open transaction, it joins
    /// it and the caller's name stands.
    @discardableResult
    public func restoreVersion(_ name: String) -> Bool {
        guard let version = versionsStore.first(where: { $0.label == name }) else {
            return false
        }
        let doc = version.document
        let opens = !inTxn
        withTxn {
            if opens { nameTxn("restore version \(name)") }
            document = doc
        }
        return true
    }

    private func notify() {
        for listener in listeners {
            listener(document)
        }
    }
}
