"""Observable model that holds the current document.

Views register callbacks via on_document_changed to be notified
whenever the document is replaced.
"""

from collections.abc import Callable
from dataclasses import dataclass, field, replace

from document.document import Document, Selection
from document.op_log import ACTOR_ARTIST, PrimitiveOp, Transaction
from geometry.element import Fill, RgbColor, Stroke
# OP_LOG.md Increment 2: the canonical "net document change is byte-identical"
# comparison for the commit no-op rule (the same canonicalization the
# cross-language gate uses).
from geometry.test_json import document_to_test_json


@dataclass
class _PendingTxn:
    """The transaction being accumulated between begin_txn and commit_txn."""
    name: str | None = None
    ops: list[PrimitiveOp] = field(default_factory=list)
    doc_at_begin: Document | None = None


@dataclass
class Version:
    """A named version point (OP_LOG.md Increment 3a / VISION.md §6.9). Stores
    the document at a labeled journal cursor position so ``restore_version`` is
    O(1) and sound regardless of whether the intervening transactions carry
    replayable ops. Mirrors ``Version`` in ``jas_dioxus`` (without the paired
    id_index, which this app does not maintain on the Model)."""
    label: str
    journal_head: int
    document: Document


@dataclass(frozen=True)
class EditingTarget:
    """The target that drawing tools operate on. The default is the
    document's normal content; mask-editing mode switches the
    target to a specific element's mask subtree so new shapes land
    inside ``element.mask.subtree`` instead of the selected layer.

    ``mask_path is None`` means content-editing mode (the default);
    a tuple-of-ints ``mask_path`` identifies the masked element
    whose subtree is the drawing target.

    Mirrors ``EditingTarget`` in ``jas_dioxus`` / ``JasSwift`` /
    ``jas_ocaml``. OPACITY.md §Preview interactions.
    """
    mask_path: tuple[int, ...] | None = None

    @staticmethod
    def content() -> "EditingTarget":
        """The default editing target — the document's normal content."""
        return EditingTarget(mask_path=None)

    @staticmethod
    def mask(path: tuple[int, ...] | list[int]) -> "EditingTarget":
        """Mask-editing mode: ``path`` identifies the masked element."""
        return EditingTarget(mask_path=tuple(path))

    @property
    def is_mask(self) -> bool:
        return self.mask_path is not None

_MAX_UNDO = 100
_next_untitled = 1


def _fresh_filename() -> str:
    global _next_untitled
    name = f"Untitled-{_next_untitled}"
    _next_untitled += 1
    return name


class Model:
    """Holds an immutable Document and notifies listeners on change."""

    def __init__(self, document: Document = Document(),
                 filename: str | None = None):
        if filename is None:
            filename = _fresh_filename()
        self._document = document
        self._filename = filename
        self._listeners: list[Callable[[Document], None]] = []
        self._filename_listeners: list[Callable[[str], None]] = []
        self._undo_stack: list[Document] = []
        self._redo_stack: list[Document] = []
        self._undo_remaps: list[list] = []
        self._redo_remaps: list[list] = []
        self._pending_remaps: list = []
        # OP_LOG.md Increment 2: the journal-head cursor. An uncapped count of
        # undoable edits applied (snapshot increments it, undo/redo move it),
        # so is_modified is journal_head != saved_journal_head — undo back to the
        # saved point reads as not-modified. Replaces the old identity compare
        # against a saved-document reference. (Cursor-only port: tied to the
        # existing snapshot/undo/redo mechanism, not a transaction bracket.)
        self._journal_head: int = 0
        self._saved_journal_head: int = 0
        # OP_LOG.md Increment 2 (full journal): the typed Transaction journal
        # layered on the snapshot stacks. Built via begin_txn/commit_txn/record_op
        # (the op_apply / harness path); production snapshot() edits advance the
        # journal_head cursor but record no Transaction (opaque). See op_log.py.
        self._op_journal: list[Transaction] = []
        self._pending_txn: _PendingTxn | None = None
        self._in_txn: bool = False
        # The action whose effect batch is running, set by the batch's journal
        # owner (``run_effects``, OP_LOG.md §9) for its duration and read by
        # ``begin_txn``, so every bracket (``edit_document``, ``with_txn``, or
        # direct ``begin_txn``) that opens a transaction inside the batch names
        # it (row 415). ``None`` outside an action.
        self.batch_action_name: str | None = None
        self._next_txn_counter: int = 0
        # OP_LOG.md Increment 3a: named version points (VISION.md §6.9). Each
        # labels a journal cursor position and stores the document at that
        # point, so restore_version is O(1) and sound even though production
        # transactions are opaque (no op replay needed). The label is also
        # written onto the journal's transaction at that head (the `label`
        # field reserved in Increment 2) so it serializes into the journal
        # artifact.
        self._versions: list[Version] = []
        self.default_fill: Fill | None = None
        self.default_stroke: Stroke | None = Stroke(color=RgbColor(0, 0, 0))
        self.fill_on_top: bool = True
        self.recent_colors: list[str] = []
        # Live reference to the active in-place text-editing session,
        # if any. TypeTool / TypeOnPathTool publish their session here
        # while editing so the Character-panel pipeline can reach it.
        # Cleared when the session ends. Type is
        # ``tools.text_edit.TextEditSession | None`` but we avoid the
        # import at module top to keep document/ free of tools/
        # dependencies.
        self.current_edit_session = None
        # Mask-editing mode state. Defaults to content-mode; flipped
        # to mask-mode when the user clicks the Opacity panel's
        # MASK_PREVIEW with a masked selection.
        # OPACITY.md §Preview interactions.
        self.editing_target: EditingTarget = EditingTarget.content()
        # Mask-isolation path. When non-None, the canvas renders
        # only the mask subtree of the element at this path,
        # hiding everything else. Entered by Alt/Option-clicking
        # MASK_PREVIEW; exited by Alt-clicking again.
        # OPACITY.md §Preview interactions.
        self.mask_isolation_path: tuple[int, ...] | None = None
        # Align key object path (ALIGN.md §Panel state).
        self.align_key_object_path: tuple[int, ...] | None = None
        # Layers panel path-keyed state (row 891): collapsed containers,
        # inline rename target, isolation stack, and panel row selection.
        # Carried through structural edits, undo, and redo in
        # ``_apply_focus_remaps``.
        self.layers_collapsed: set[tuple[int, ...]] = set()
        self.layers_renaming: tuple[int, ...] | None = None
        self.layers_isolation_stack: list[tuple[int, ...]] = []
        self.layers_panel_selection: list[tuple[int, ...]] = []
        # Per-document view state (per ZOOM_TOOL.md §State persistence).
        # Persists across tab switches within a session; reset to
        # defaults on document open. Not serialized to disk in Phase 1.
        self.zoom_level: float = 1.0
        self.view_offset_x: float = 0.0
        self.view_offset_y: float = 0.0
        # Canvas viewport dimensions in screen-space pixels. Updated
        # by the canvas widget on layout / resize. Read by
        # doc.zoom.fit_* effects to compute the new zoom factor.
        # Defaults match workspace/layout.yaml canvas_pane
        # default_position.
        self.viewport_w: float = 888.0
        self.viewport_h: float = 900.0
        self.viewport_measured: bool = False
        # Center the canvas view on the current artboard at
        # construction time using the default viewport. The first
        # canvas paint with the real viewport will re-center.
        self.center_view_on_current_artboard()

    def sync_viewport_size(self, cw: float, ch: float) -> None:
        """Record the canvas widget's reported pixel dimensions. On the
        first positive report (``not self.viewport_measured``), mark the
        viewport measured and run the opening view; subsequent reports
        update ``viewport_w`` / ``viewport_h`` without resetting zoom or
        pan — even when the first report is ``888 x 900`` (row 915).
        """
        if not (cw > 0.0 and ch > 0.0):
            return
        first = not self.viewport_measured
        self.viewport_measured = True
        self.viewport_w = float(cw)
        self.viewport_h = float(ch)
        if first:
            self.center_view_on_current_artboard()

    def center_view_on_current_artboard(self) -> None:
        """Center the canvas view on the current artboard using the
        stored ``viewport_w`` / ``viewport_h``. If the artboard
        fits at the current zoom, set pan to center it; otherwise
        apply fit-inside semantics with 20px screen-space padding.
        Per ZOOM_TOOL.md §Document-open behavior.
        """
        artboards = list(self._document.artboards)
        if not artboards or self.viewport_w <= 0 or self.viewport_h <= 0:
            return
        ab = artboards[0]
        ab_w = float(ab.width)
        ab_h = float(ab.height)
        ab_x = float(ab.x)
        ab_y = float(ab.y)
        fits = (ab_w * self.zoom_level <= self.viewport_w
                and ab_h * self.zoom_level <= self.viewport_h)
        if fits:
            self.view_offset_x = (
                self.viewport_w / 2.0 - (ab_x + ab_w / 2.0) * self.zoom_level)
            self.view_offset_y = (
                self.viewport_h / 2.0 - (ab_y + ab_h / 2.0) * self.zoom_level)
        else:
            pad = 20.0
            avail_w = self.viewport_w - 2.0 * pad
            avail_h = self.viewport_h - 2.0 * pad
            if avail_w > 0 and avail_h > 0:
                z_fit = min(avail_w / ab_w, avail_h / ab_h)
                z_clamped = max(0.1, min(64.0, z_fit))
                self.zoom_level = z_clamped
                self.view_offset_x = (
                    self.viewport_w / 2.0 - (ab_x + ab_w / 2.0) * z_clamped)
                self.view_offset_y = (
                    self.viewport_h / 2.0 - (ab_y + ab_h / 2.0) * z_clamped)

    @property
    def filename(self) -> str:
        return self._filename

    @filename.setter
    def filename(self, filename: str) -> None:
        self._filename = filename
        for listener in self._filename_listeners:
            listener(filename)

    @property
    def document(self) -> Document:
        return self._document

    # OP_LOG.md Increment 1 (enforced chokepoint, mirroring jas_dioxus
    # ``model.rs``): three writes funnel into one private ``_write_document``.
    #   - ``set_document``      — UNDOABLE write; asserts ``_in_txn`` is open.
    #   - ``edit_document``     — SELF-BRACKETING undoable write (opens+commits
    #                             its own txn if none is open, else joins the
    #                             caller's). This is what the Controller mutators
    #                             use, so a standalone edit is a complete one-step
    #                             undo and a nested one joins the owning action.
    #   - ``set_document_unbracketed`` — sanctioned NON-undoable write
    #                             (selection / preview re-apply / live drag /
    #                             view-state / undo-redo history-nav / test
    #                             setup); never asserts (OP_LOG.md §7/§8).
    # The bare ``document`` property setter routes to ``set_document`` so it is
    # the ENFORCED undoable path: a bare ``model.document = ...`` outside a
    # transaction trips the assert (the oracle). Writes that are deliberately
    # not undoable must say so by calling ``set_document_unbracketed`` directly.

    @document.setter
    def document(self, document: Document) -> None:
        self.set_document(document)

    def _write_document(self, document: Document) -> None:
        """The single committing write to ``self._document``: overwrite and
        notify listeners. Both ``set_document`` and ``set_document_unbracketed``
        funnel here so there is exactly one place document content is committed.
        Mirrors the Rust private ``write_document``."""
        old = self._document
        self._document = document
        if self.align_key_object_path is not None and old.selection != self._document.selection:
            kp = tuple(self.align_key_object_path)
            still_sel = any(es.path == kp for es in self._document.selection)
            same_el = old.get_element_opt(kp) == self._document.get_element_opt(kp)
            if not (still_sel and same_el):
                self.align_key_object_path = None
        self._notify()

    def _open_focus_paths(self) -> list[tuple[int, ...]]:
        """Collect all currently open focus paths across the four focus fields."""
        paths: list[tuple[int, ...]] = []
        if self.editing_target.is_mask and self.editing_target.mask_path is not None:
            paths.append(tuple(self.editing_target.mask_path))
        if self.mask_isolation_path is not None:
            paths.append(tuple(self.mask_isolation_path))
        sess = self.current_edit_session
        if sess is not None and getattr(sess, "is_open", True):
            paths.append(tuple(sess.path))
        if self.align_key_object_path is not None:
            paths.append(tuple(self.align_key_object_path))
        return paths

    def _plain_write_moved_open_focus(self, old_doc: Document, new_doc: Document) -> bool:
        """True if a plain (unremapped) document write moved, removed, wrapped,
        or unwrapped an open focus path (or shifted its ancestor container in a
        way that is not a pure end-append). Mirrors Rust
        ``Model::plain_write_moved_open_focus`` and Swift ``plainWriteMovedOpenFocus``."""
        from geometry.element import Group, Layer, ReferenceElem, TransformedElem

        open_paths = self._open_focus_paths()
        if not open_paths:
            return False

        def _path_children(el):
            if isinstance(el, TransformedElem):
                return (el.child,)
            if isinstance(el, Group):
                return el.children
            return ()

        def _doc_has_id(doc: Document, target_id: str) -> bool:
            def _walk(el) -> bool:
                if getattr(el, "id", None) == target_id:
                    return True
                if isinstance(el, TransformedElem):
                    return _walk(el.child)
                if isinstance(el, Group):
                    return any(_walk(c) for c in el.children)
                return False
            return any(_walk(layer) for layer in doc.layers) or any(_walk(sym) for sym in doc.symbols)

        def _slot_unchanged_or_appended(old_el, new_el) -> bool:
            if old_el == new_el:
                return True
            if type(old_el) is not type(new_el):
                return False
            if getattr(old_el, "id", None) != getattr(new_el, "id", None):
                return False
            if isinstance(old_el, Layer):
                if old_el.name != new_el.name:
                    return False
                if len(new_el.children) < len(old_el.children):
                    return False
                return all(
                    _slot_unchanged_or_appended(oc, nc)
                    for oc, nc in zip(old_el.children, new_el.children)
                )
            if isinstance(old_el, Group):
                if len(new_el.children) < len(old_el.children):
                    return False
                return all(
                    _slot_unchanged_or_appended(oc, nc)
                    for oc, nc in zip(old_el.children, new_el.children)
                )
            return False

        for p in open_paths:
            old_el = old_doc.get_element_opt(p)
            if old_el is None:
                continue
            new_el = new_doc.get_element_opt(p)
            if new_el is None:
                return True
            for d in range(len(p)):
                if d == 0:
                    old_kids = old_doc.layers
                    new_kids = new_doc.layers
                else:
                    old_kids = _path_children(old_doc.get_element_opt(p[:d]))
                    new_kids = _path_children(new_doc.get_element_opt(p[:d]))
                if len(new_kids) < len(old_kids):
                    return True
                if len(new_kids) > len(old_kids):
                    idx = p[d]
                    for i in range(idx):
                        if not _slot_unchanged_or_appended(old_kids[i], new_kids[i]):
                            return True
                    if d < len(p) - 1:
                        oi, ni = old_kids[idx], new_kids[idx]
                        if (
                            type(oi) is not type(ni)
                            or getattr(oi, "id", None) != getattr(ni, "id", None)
                            or (isinstance(oi, Layer) and oi.name != ni.name)
                        ):
                            return True
                    else:
                        if not _slot_unchanged_or_appended(old_kids[idx], new_kids[idx]):
                            oid = getattr(old_kids[idx], "id", None)
                            if oid is None or getattr(new_kids[idx], "id", None) != oid:
                                return True
            for d in range(1, len(p) + 1):
                q = p[:d]
                oe = old_doc.get_element_opt(q)
                ne = new_doc.get_element_opt(q)
                if oe is None or ne is None:
                    return True
                if isinstance(oe, TransformedElem) != isinstance(ne, TransformedElem):
                    return True
                oe_is_group = isinstance(oe, Group) and not isinstance(oe, Layer)
                ne_is_group = isinstance(ne, Group) and not isinstance(ne, Layer)
                if oe_is_group != ne_is_group and not isinstance(oe, ReferenceElem):
                    return True
            old_id = getattr(old_el, "id", None)
            if old_id is not None and getattr(new_el, "id", None) != old_id:
                if _doc_has_id(new_doc, old_id):
                    return True
        return False

    def set_document(self, document: Document) -> None:
        """Replace the document — the committing write for UNDOABLE mutations.
        The ``assert self._in_txn`` is LIVE (OP_LOG.md Increment 1, enforced
        chokepoint): any undoable edit that skipped the transaction bracket fails
        the test suite, so the journal cursor is complete by construction.
        Self-bracketing mutators use ``edit_document``; sanctioned non-undoable
        writes use ``set_document_unbracketed`` (which never asserts). Mirrors
        the Rust ``set_document``."""
        assert self._in_txn, (
            "set_document outside a transaction: undoable edits use begin_txn/"
            "commit_txn or with_txn; Controller mutators use edit_document; "
            "non-undoable writes (selection, preview, live-drag, view-state, "
            "undo/redo, test setup) use set_document_unbracketed."
        )
        assert not self._plain_write_moved_open_focus(self._document, document), (
            "set_document moved or removed an open focus path without a PathRemap: "
            "use edit_document_with_remap for structural edits."
        )
        self._write_document(document)

    def edit_document(self, document: Document) -> None:
        """Self-bracketing undoable write: if no transaction is open, wrap this
        edit in its own begin/commit (one undo step); if one is already open,
        just write (joining the caller's transaction). This is what the
        ``Controller`` mutators use, so a standalone call (a unit test, or a
        direct Controller call) is a complete one-step undo, while the same
        method called inside a UI ``with_txn`` / ``begin_txn`` joins that action
        — production behavior is unchanged, and no test needs an explicit
        bracket. Distinct from ``set_document`` (which asserts a transaction is
        already open) and ``set_document_unbracketed`` (non-undoable). Mirrors
        the Rust ``edit_document``."""
        assert not self._plain_write_moved_open_focus(self._document, document), (
            "edit_document moved or removed an open focus path without a PathRemap: "
            "use edit_document_with_remap for structural edits."
        )
        opened = not self._in_txn
        if opened:
            self.begin_txn()
        self._write_document(document)
        if opened:
            self.commit_txn()

    def set_document_unbracketed(self, document: Document) -> None:
        """Committing write for sanctioned NON-undoable mutations — selection-
        only and pure view-state changes, dialog-preview re-apply, live drag,
        and test setup (OP_LOG.md §7/§8). Same effect as ``set_document`` but the
        distinct name is what lets the live ``_in_txn`` guard in ``set_document``
        tell "deliberately not undoable" from "forgot to open a transaction":
        this path never asserts. Mirrors the Rust
        ``set_document_unbracketed``.

        Every selection is written here, so here it is made
        ``Selection.outermost`` (LAYER_STRUCTURE.md, 16.4), whoever built it."""
        self._write_document(replace(document, selection=Selection.of(document.selection).outermost()))

    def edit_document_with_remap(self, document: Document, remap) -> None:
        """Structural edit write: apply ``remap`` to focus paths
        (``editing_target``, ``mask_isolation_path``, ``current_edit_session``)
        and record it on the active transaction so undo/redo keep them aligned."""
        opened = not self._in_txn
        if opened:
            self.begin_txn()
        old = self._document
        self._pending_remaps.append(remap)
        self._document = document
        self._apply_focus_remaps(old, [remap])
        self._notify()
        if opened:
            self.commit_txn()

    def _apply_focus_remaps(self, old_doc: Document, remaps: list) -> None:
        """Remap (or close when deleted, never clamp) ``editing_target``,
        ``mask_isolation_path``, and ``current_edit_session`` across ``remaps``."""
        from geometry.element import Text, TextPath, Visibility

        def _chain(path: tuple[int, ...]) -> tuple[int, ...] | None:
            cur: tuple[int, ...] | None = path
            for rm in remaps:
                if cur is None:
                    return None
                cur = rm.map_path(cur)
            return cur

        if self.editing_target.is_mask and self.editing_target.mask_path is not None:
            mapped = _chain(self.editing_target.mask_path)
            if mapped is None:
                self.editing_target = EditingTarget.content()
            else:
                el = self._document.get_element_opt(mapped)
                if el is None or getattr(el, "mask", None) is None:
                    self.editing_target = EditingTarget.content()
                else:
                    self.editing_target = EditingTarget.mask(mapped)

        if self.mask_isolation_path is not None:
            mapped = _chain(self.mask_isolation_path)
            if mapped is None:
                self.mask_isolation_path = None
            else:
                el = self._document.get_element_opt(mapped)
                if el is None or getattr(el, "mask", None) is None:
                    self.mask_isolation_path = None
                else:
                    self.mask_isolation_path = mapped

        sess = self.current_edit_session
        if sess is not None:
            old_path = tuple(sess.path)
            mapped = _chain(old_path)
            if mapped is None:
                if hasattr(sess, "is_open"):
                    sess.is_open = False
                self.current_edit_session = None
            else:
                el = self._document.get_element_opt(mapped)
                old_el = old_doc.get_element_opt(old_path)
                same_letters = (
                    isinstance(el, (Text, TextPath))
                    and isinstance(old_el, (Text, TextPath))
                    and el.content == old_el.content
                )
                hidden = self._document.effective_visibility(mapped) == Visibility.INVISIBLE
                locked = self._document.effective_locked(mapped)
                if same_letters and not hidden and not locked:
                    sess.path = mapped
                else:
                    if hasattr(sess, "is_open"):
                        sess.is_open = False
                    self.current_edit_session = None

        if self.align_key_object_path is not None:
            old_kp = tuple(self.align_key_object_path)
            mapped_kp = _chain(old_kp)
            if mapped_kp is None:
                self.align_key_object_path = None
            else:
                still_sel = any(es.path == mapped_kp for es in self._document.selection)
                if remaps:
                    same_el = self._document.get_element_opt(mapped_kp) is not None
                else:
                    same_el = old_doc.get_element_opt(old_kp) == self._document.get_element_opt(mapped_kp)
                self.align_key_object_path = mapped_kp if (still_sel and same_el) else None

        if remaps:
            if self.layers_collapsed:
                next_collapsed: set[tuple[int, ...]] = set()
                for p in self.layers_collapsed:
                    mp = _chain(tuple(p))
                    if mp is not None:
                        next_collapsed.add(mp)
                self.layers_collapsed = next_collapsed

            if self.layers_renaming is not None:
                self.layers_renaming = _chain(tuple(self.layers_renaming))

            if self.layers_isolation_stack:
                next_iso: list[tuple[int, ...]] = []
                for p in self.layers_isolation_stack:
                    mp = _chain(tuple(p))
                    if mp is None:
                        break
                    next_iso.append(mp)
                self.layers_isolation_stack = next_iso

            if self.layers_panel_selection:
                next_sel: list[tuple[int, ...]] = []
                for p in self.layers_panel_selection:
                    mp = _chain(tuple(p))
                    if mp is not None and mp not in next_sel:
                        next_sel.append(mp)
                self.layers_panel_selection = next_sel

    def snapshot(self) -> None:
        """Save the current document state for undo."""
        self._undo_stack.append(self._document)
        self._undo_remaps.append([])
        if len(self._undo_stack) > _MAX_UNDO:
            self._undo_stack.pop(0)
            self._undo_remaps.pop(0)
        self._redo_stack.clear()
        self._redo_remaps.clear()
        # Advance the journal cursor: one undoable edit (OP_LOG.md §5). The
        # counter is uncapped, unlike the MAX_UNDO-capped stack, so is_modified
        # stays correct past the cap.
        self._journal_head += 1

    # ── Preview snapshot (dialog Preview flows) ────────────────
    # Out-of-band snapshot used by the Scale / Rotate / Shear
    # Options dialogs. Captured at dialog open, restored on
    # Cancel, cleared on OK. Distinct from _undo_stack so
    # preview-driven applies do not pollute undo history.
    # See SCALE_TOOL.md §Preview.

    def capture_preview_snapshot(self) -> None:
        self._preview_doc_snapshot: Document | None = self._document

    def restore_preview_snapshot(self) -> None:
        snap = getattr(self, "_preview_doc_snapshot", None)
        if snap is not None:
            self._document = snap
            self._notify()

    def clear_preview_snapshot(self) -> None:
        self._preview_doc_snapshot = None

    @property
    def has_preview_snapshot(self) -> bool:
        return getattr(self, "_preview_doc_snapshot", None) is not None

    def undo(self) -> None:
        """Restore the previous document state."""
        if not self._undo_stack:
            return
        old = self._document
        self._redo_stack.append(self._document)
        remaps = self._undo_remaps.pop() if self._undo_remaps else []
        self._redo_remaps.append(remaps)
        self._document = self._undo_stack.pop()
        inv_remaps = [rm.inverse() for rm in reversed(remaps)]
        self._apply_focus_remaps(old, inv_remaps)
        if self._journal_head > 0:
            self._journal_head -= 1
        self._notify()

    def redo(self) -> None:
        """Re-apply a previously undone document state."""
        if not self._redo_stack:
            return
        old = self._document
        self._undo_stack.append(self._document)
        remaps = self._redo_remaps.pop() if self._redo_remaps else []
        self._undo_remaps.append(remaps)
        self._document = self._redo_stack.pop()
        self._apply_focus_remaps(old, remaps)
        self._journal_head += 1
        self._notify()

    @property
    def is_modified(self) -> bool:
        # OP_LOG.md §9 unified semantics: the journal-head cursor, so undo back
        # to the saved point reads as not-modified (and a non-undoable write
        # that does not snapshot does not mark the document modified).
        return self._journal_head != self._saved_journal_head

    def mark_saved(self) -> None:
        """Mark the current journal cursor as the saved version."""
        self._saved_journal_head = self._journal_head
        self._notify()

    @property
    def can_undo(self) -> bool:
        return len(self._undo_stack) > 0

    @property
    def can_redo(self) -> bool:
        return len(self._redo_stack) > 0

    # ── Transaction journal (OP_LOG.md Increment 2, full journal) ──────────
    #
    # begin_txn / commit_txn build the typed Transaction journal (the op_apply /
    # harness path). They sit alongside snapshot() (the production undoable-edit
    # boundary, which advances the journal_head cursor but records no
    # Transaction). Both advance journal_head; a given flow uses one path or the
    # other. record_op / name_txn populate the open transaction.

    @property
    def journal(self) -> list[Transaction]:
        return self._op_journal

    @property
    def journal_head(self) -> int:
        return self._journal_head

    @property
    def in_txn(self) -> bool:
        """True while a transaction is open (between begin_txn and
        commit_txn/abort_txn). Read by ``op_apply``'s lazy begin_txn so a bare
        drag frame opens (and the batch owner commits) exactly one transaction
        (OP_LOG.md §9, Increment 3b-B)."""
        return self._in_txn

    def begin_txn(self) -> None:
        """Open an undoable transaction: push the pre-edit checkpoint (no
        redo-clear — that moves to commit_txn). Idempotent while already open."""
        if self._in_txn:
            return
        self._undo_stack.append(self._document)
        self._undo_remaps.append([])
        if len(self._undo_stack) > _MAX_UNDO:
            self._undo_stack.pop(0)
            self._undo_remaps.pop(0)
        self._in_txn = True
        self._pending_remaps = []
        # A transaction OPENED inside an action's batch takes the action's name,
        # by any bracket (``edit_document``, ``with_txn``, or direct
        # ``begin_txn``, row 415). Named at the open so a later explicit
        # ``name_txn`` still wins.
        self._pending_txn = _PendingTxn(
            name=self.batch_action_name,
            doc_at_begin=self._document,
        )

    def commit_txn(self) -> None:
        """Finalize the open transaction. No-op rule (OP_LOG.md §5/§9): a
        zero-net-change transaction is not journaled and its undo checkpoint is
        dropped. Otherwise append one Transaction (deterministic txn-N id),
        truncating the journal's redo tail at journal_head, and clear redo."""
        if not self._in_txn:
            return
        self._in_txn = False
        pending = self._pending_txn
        self._pending_txn = None
        remaps = list(self._pending_remaps)
        self._pending_remaps = []
        checkpoint = self._undo_stack[-1] if self._undo_stack else None
        # No-op rule + P6 hardening (OP_LOG.md §9): a transaction whose net
        # document change is byte-identical is dropped. The canonical
        # document_to_test_json OMITS Path brush fields (stroke_brush /
        # stroke_brush_overrides), so a brush-only edit (set_attr_on_selection)
        # would FALSELY read as a no-op under the JSON compare alone. AND a
        # structural layers/symbols object compare onto the JSON compare so a
        # brush-only edit is correctly journaled. Mirrors the Rust commit_txn.
        no_net_change = checkpoint is not None and (
            self._document is checkpoint
            or (
                document_to_test_json(self._document)
                == document_to_test_json(checkpoint)
                and self._document.layers == checkpoint.layers
                and self._document.symbols == checkpoint.symbols
            )
        )
        if no_net_change:
            if self._undo_stack:
                self._undo_stack.pop()
            if self._undo_remaps:
                self._undo_remaps.pop()
            return

        # ── Per-frame drag coalescing (OP_LOG.md §9 follow-up) ─────────────
        #
        # A live drag commits ONE transaction PER FRAME: selection.yaml fires
        # doc.snapshot only on the first mousemove, and each subsequent
        # on_mousemove is its own run_effects batch that begin_txns + commits.
        # So a drag of N frames lands as N consecutive single-op move
        # transactions in the journal — verbose, and N separate undo steps.
        #
        # Coalesce ADJACENT same-gesture move transactions into ONE (summed
        # delta), which also collapses the N undo steps into one. This is the
        # ONLY correct layer: record_op only ever sees the ops WITHIN one
        # pending_txn (a drag puts each frame's move in a SEPARATE pending_txn),
        # so the two consecutive drag moves only become adjacent HERE, where the
        # pending txn is finalized against the journal tip. The no-op rule above
        # runs FIRST, unchanged — a zero-delta single frame is dropped before we
        # ever reach coalescing. Coalescable verbs are EXACTLY the additive
        # translates of the same target set (move_selection / move_by_ids);
        # never copy_selection/copy_by_ids (non-additive), never select_* (run
        # boundaries). Mirrors the Rust try_coalesce_drag_frame.
        #
        # ALT-COPY PATH B (selection.yaml: Alt pressed MID-drag): the pre-copy
        # drag moved the original, then doc.preview.restore reverted it OUTSIDE
        # the journal before doc.copy_selection ran. That leaves the tip move
        # dead (its target round-tripped) yet still journaled. Drop it first, so
        # the copy lands on the pre-drag checkpoint as the sole entry — one undo
        # step, and a journal that still replays to the live document. Mirrors
        # the Rust drop_round_tripped_move_before_copy.
        self._drop_round_tripped_move_before_copy(pending)

        if self._try_coalesce_drag_frame(pending):
            # Merged into the journal tip in place; the pending txn is dropped
            # and its redundant undo checkpoint popped, so the undo stack and
            # the journal cursor stay in lock-step (one drag == one undo step).
            return

        if self._undo_remaps:
            self._undo_remaps[-1] = remaps
        self._redo_stack.clear()
        self._redo_remaps.clear()
        del self._op_journal[self._journal_head:]
        parent = self._op_journal[-1].txn_id if self._op_journal else None
        self._op_journal.append(Transaction(
            txn_id=f"txn-{self._next_txn_counter}",
            ops=list(pending.ops) if pending else [],
            name=pending.name if pending else None,
            actor=ACTOR_ARTIST,
            parent=parent,
            lamport=self._next_txn_counter,
        ))
        self._next_txn_counter += 1
        self._journal_head = len(self._op_journal)

    # Verbs eligible for per-frame drag coalescing: EXACTLY the additive
    # translates of the same target set via Controller.move_selection. Never
    # copy_selection/copy_by_ids (a copy is non-additive — two copies != one),
    # never the selection-only verbs (run boundaries).
    _COALESCABLE = ("move_selection", "move_by_ids")
    # The copy verbs. A drag-move that CONTINUES a just-laid copy folds into
    # that copy's own offset (Branch A); a copy that lands on a round-tripped
    # tip move drops the dead move (_drop_round_tripped_move_before_copy). Two
    # copies still never coalesce. Mirrors the Rust COPY_VERBS / MOVE_VERBS.
    _COPY_VERBS = ("copy_selection", "copy_by_ids")
    _MOVE_VERBS = ("move_selection", "move_by_ids")

    def _try_coalesce_drag_frame(self, pending: "_PendingTxn | None") -> bool:
        """Per-frame drag coalescing (OP_LOG.md §9 follow-up). Called by
        commit_txn AFTER the no-op early-return and BEFORE the normal
        truncate/append: try to merge the just-finalized pending transaction
        ``T_new`` into the journal tip ``T_prev = op_journal[journal_head - 1]``
        as a summed-delta translate. Returns ``True`` iff it coalesced (the
        caller then returns early — the pending txn was absorbed, no new journal
        entry, and the redundant undo checkpoint was popped so the undo stack
        stays in lock-step with the journal cursor: one continuous drag == one
        undo step).

        PREDICATE (all must hold):
         (guard) we are at the journal TIP: ``journal_head == len(op_journal)``.
           If the user undid then dragged, ``journal_head < len``, and the tail
           about to be truncated is NOT a valid merge target — do not coalesce.
         (a) ``T_new`` has EXACTLY ONE op whose verb is a coalescable translate
             (move_selection or move_by_ids).
         (b) ``T_prev.ops[-1]`` exists and has the SAME verb.
         (c) targets BYTE-EQUAL: ``T_prev.ops[-1].targets == T_new.ops[0].targets``
             (for move_by_ids the params ``ids`` array must ALSO be byte-equal —
             though (e) already covers it).
         (d) SAME NAME: ``T_prev.name == T_new.name`` — drag-scoped, so two
             DELIBERATE separate same-target moves stay distinct undo steps.
         (e) the ONLY params that differ are dx/dy: strip dx/dy from both and
             require the remainder byte-equal.

        MERGE: sum ``T_new``'s dx/dy into ``T_prev``'s last op's params in place
        and drop ``T_new`` entirely. NET-ZERO WHOLE-DRAG: if the merged op's net
        delta is (0,0) AND the merged ``T_prev`` now byte-matches its ORIGIN
        checkpoint (the whole drag round-tripped), drop ``T_prev`` too and pop
        its origin checkpoint — the no-op rule extended across the coalesced run,
        leaving no journal entry and no undo step. Coalescing pops the LATER
        checkpoint and keeps the EARLIER/origin one, so the origin byte-compare
        stays valid. Mirrors the Rust ``try_coalesce_drag_frame``.
        """
        # (guard) only at the journal tip; a post-undo drag must not merge into
        # the about-to-be-truncated redo tail.
        if self._journal_head != len(self._op_journal):
            return False
        # (a) T_new is exactly one coalescable move op.
        if pending is None or len(pending.ops) != 1:
            return False
        new_op = pending.ops[0]
        if new_op.op not in self._COALESCABLE:
            return False
        # T_prev = the journal tip; its LAST op is the merge target.
        if not self._op_journal:
            return False
        prev = self._op_journal[-1]
        # (d) same drag-scoped name.
        if prev.name != pending.name:
            return False
        if not prev.ops:
            return False
        prev_op = prev.ops[-1]

        def num(p: dict, key: str) -> float:
            v = p.get(key)
            return float(v) if isinstance(v, (int, float)) \
                and not isinstance(v, bool) else 0.0

        # ── Branch A: a drag-move that CONTINUES a just-laid copy. ─────────
        # The alt-drag-copy gesture (selection.yaml) journals copy_selection
        # and then drags the new duplicate with move_selection frames. The
        # copy's RESULTING selection is what each move translates, so summing
        # the move delta into the copy op's own dx/dy reproduces the final
        # position as ONE op / ONE undo step. We do NOT compare targets here:
        # the copy op records the SOURCE ids (the duplicate is born id-less),
        # while the move records the COPY's ids, so they legitimately differ
        # for id-bearing elements — the journal-tip + same-name + single-move
        # adjacency is the drag-continuation signal (mirrors the move+move
        # case, where the gesture boundary is likewise the discriminator).
        # Runs BEFORE the move+move (b) same-verb branch. Mirrors the Rust
        # try_coalesce_drag_frame Branch A.
        if prev_op.op in self._COPY_VERBS:
            merged_dx = num(prev_op.params, "dx") + num(new_op.params, "dx")
            merged_dy = num(prev_op.params, "dy") + num(new_op.params, "dy")
            prev_op.params["dx"] = merged_dx
            prev_op.params["dy"] = merged_dy
            # Drop the per-frame checkpoint — this frame adds no undo step.
            if self._undo_stack:
                self._undo_stack.pop()
            if self._undo_remaps:
                self._undo_remaps.pop()
            return True

        # ── Branch B: the original move+move fold (same verb). ────────────
        # (b) same verb.
        if prev_op.op != new_op.op:
            return False
        # (c) byte-equal targets (and, for move_by_ids, byte-equal ``ids``).
        if prev_op.targets != new_op.targets:
            return False
        if new_op.op == "move_by_ids" and \
                prev_op.params.get("ids") != new_op.params.get("ids"):
            return False
        # (e) the only params that differ are dx/dy: strip dx/dy from both and
        # require the remainder byte-equal. (This also catches a move_by_ids
        # whose non-``ids`` payload diverged, and any future param a verb grows.)
        def strip(p: dict) -> dict:
            return {k: v for k, v in p.items() if k not in ("dx", "dy")}
        if strip(prev_op.params) != strip(new_op.params):
            return False

        # ── MERGE: sum dx/dy into T_prev's last op in place. ──────────────
        merged_dx = num(prev_op.params, "dx") + num(new_op.params, "dx")
        merged_dy = num(prev_op.params, "dy") + num(new_op.params, "dy")
        prev_op.params["dx"] = merged_dx
        prev_op.params["dy"] = merged_dy

        # Pop the redundant per-frame undo checkpoint (the same mechanism the
        # no-op rule uses): this frame contributes no new undo step, so the undo
        # stack stays in lock-step with the (unchanged) journal length. After
        # this pop, ``_undo_stack[-1]`` is T_prev's ORIGIN checkpoint.
        if self._undo_stack:
            self._undo_stack.pop()
        if self._undo_remaps:
            self._undo_remaps.pop()

        # ── NET-ZERO WHOLE-DRAG: the coalesced run round-tripped. ─────────
        # If the merged delta is exactly (0,0) AND the live document now
        # byte-matches T_prev's origin checkpoint, the whole drag (including this
        # frame) cancelled out: drop T_prev entirely and pop its origin
        # checkpoint too, so a round-trip drag leaves NO journal entry and NO
        # undo step (the no-op rule, extended across the coalesced run).
        if merged_dx == 0.0 and merged_dy == 0.0:
            origin = self._undo_stack[-1] if self._undo_stack else None
            round_tripped = origin is not None and (
                document_to_test_json(self._document)
                == document_to_test_json(origin)
                and self._document.layers == origin.layers
                and self._document.symbols == origin.symbols
            )
            if round_tripped:
                self._op_journal.pop()
                self._journal_head = len(self._op_journal)
                self._undo_stack.pop()
                if self._undo_remaps:
                    self._undo_remaps.pop()
        return True

    def _drop_round_tripped_move_before_copy(
            self, pending: "_PendingTxn | None") -> bool:
        """ALT-COPY PATH B cleanup. Called by ``commit_txn`` just before the
        coalesce/append, when the committing transaction ``T_new`` is a
        copy_selection/copy_by_ids. The Selection tool's mid-drag-Alt gesture
        (selection.yaml PATH B) drags the original first — journaling a
        move_selection — then on Alt-press does doc.preview.restore (which
        reverts that move in the DOCUMENT but NOT in the journal, because
        restore_preview_snapshot writes outside any transaction) followed by
        doc.copy_selection. The journal tip is therefore a move whose target
        round-tripped: it leaves no net change yet still occupies an undo step,
        and replaying it would move the original the copy was supposed to leave
        behind. Detect that exact shape and drop the dead move, so the copy
        lands on the pre-drag checkpoint as the sole entry — keeping the whole
        gesture ONE undo step and the journal faithful to the live document.

        Fires ONLY when (guard) we are at the journal tip, ``T_new`` is a single
        copy op, the tip is a single-named move with the SAME drag-scoped name,
        the undo stack has >= 2 checkpoints, and — the discriminating test — the
        copy's ORIGIN checkpoint (the document just before the copy, i.e. after
        the restore) is BYTE-EQUAL to the tip move's ORIGIN checkpoint (the
        pre-drag document). Those are the top two undo checkpoints; equality
        means the move genuinely round-tripped (a real, kept move would leave
        the copy's origin different from the pre-move state, so the rule
        correctly leaves it as its own undo step). Reuses THIS app's checkpoint-
        equality compare (the document_to_test_json compare plus the
        layers/symbols structural compare, as in the net-zero block / no-op
        rule). The caller then appends the copy at journal_head. Returns whether
        it fired (caller ignores the bool; kept for symmetry/testability).
        Mirrors the Rust drop_round_tripped_move_before_copy.
        """
        # (guard) only at the journal tip.
        if self._journal_head != len(self._op_journal):
            return False
        # T_new is exactly one copy op.
        if pending is None or len(pending.ops) != 1 \
                or pending.ops[0].op not in self._COPY_VERBS:
            return False
        # Tip is a single move with the same drag-scoped name.
        if not self._op_journal:
            return False
        prev = self._op_journal[-1]
        if prev.name != pending.name or len(prev.ops) != 1:
            return False
        if prev.ops[0].op not in self._MOVE_VERBS:
            return False
        # The move round-tripped iff the copy's origin checkpoint (top) byte-
        # equals the move's origin checkpoint (second from top). begin_txn
        # pushed the copy's origin when the copy opened; the move's origin is
        # directly beneath it (the move already coalesced to a single entry, so
        # it owns exactly one checkpoint).
        n = len(self._undo_stack)
        if n < 2:
            return False
        copy_origin = self._undo_stack[n - 1]
        move_origin = self._undo_stack[n - 2]
        round_tripped = (
            document_to_test_json(copy_origin)
            == document_to_test_json(move_origin)
            and copy_origin.layers == move_origin.layers
            and copy_origin.symbols == move_origin.symbols
        )
        if not round_tripped:
            return False
        # Drop the dead move from the journal and remove the now-duplicate copy
        # origin checkpoint, leaving the move's (identical) origin as the copy's
        # checkpoint. The caller then appends the copy at journal_head.
        self._op_journal.pop()
        self._journal_head = len(self._op_journal)
        del self._undo_stack[n - 1]
        if n - 1 < len(self._undo_remaps):
            del self._undo_remaps[n - 1]
        return True

    def abort_txn(self) -> None:
        """Roll back the open transaction to its checkpoint, discarding it (no
        redo entry, no journal entry, no cursor move)."""
        if not self._in_txn:
            return
        self._in_txn = False
        self._pending_txn = None
        pending = list(self._pending_remaps)
        self._pending_remaps.clear()
        if self._undo_stack:
            old = self._document
            self._document = self._undo_stack.pop()
            if self._undo_remaps:
                self._undo_remaps.pop()
            inv_remaps = [rm.inverse() for rm in reversed(pending)]
            self._apply_focus_remaps(old, inv_remaps)
            self._notify()

    def with_txn(self, body: Callable[[], None]) -> None:
        """Scoped bracket: ``begin_txn``, run ``body``, ``commit_txn``.

        Commits only a transaction it opened, matching ``edit_document`` (row
        421): reached while a transaction is already open (an action's
        ``snapshot``, an outer bracket), it joins that open transaction and
        leaves it open for its caller to commit."""
        opened = not self._in_txn
        if opened:
            self.begin_txn()
        body()
        if opened:
            self.commit_txn()

    def record_op(self, op: PrimitiveOp) -> None:
        """Append a primitive op to the open transaction (no-op when none open)."""
        if self._pending_txn is not None:
            self._pending_txn.ops.append(op)

    def name_txn(self, name: str) -> None:
        """Set the open transaction's legible name (no-op when none open)."""
        if self._pending_txn is not None:
            self._pending_txn.name = name

    # ── Versioning labels (OP_LOG.md Increment 3a / VISION.md §6.9) ─────────

    @property
    def versions(self) -> list[Version]:
        """The named version points, in creation order. Test/inspection."""
        return self._versions

    def label_version(self, name: str) -> None:
        """Mark the current document state as a named version point. Stores the
        document (so restore_version is O(1) and sound even though production
        transactions are opaque) and writes ``label`` onto the journal's
        transaction at the current head (the field reserved in Increment 2), so
        the label serializes into the journal artifact. Naming is idempotent:
        re-labeling an existing name re-points it here."""
        # Stamp the label onto the most-recent committed transaction, if any
        # (a version at the origin labels no transaction).
        if self._journal_head > 0 and self._journal_head <= len(self._op_journal):
            self._op_journal[self._journal_head - 1].label = name
        version = Version(
            label=name,
            journal_head=self._journal_head,
            document=self._document,
        )
        for i, existing in enumerate(self._versions):
            if existing.label == name:
                self._versions[i] = version
                return
        self._versions.append(version)

    def restore_version(self, name: str) -> bool:
        """Restore the document to a named version. This is an ordinary
        undoable edit (one transaction "restore version N"), so it stays on the
        linear undo/redo timeline rather than jumping the cursor non-linearly;
        the no-op rule makes restoring to the already-current state a no-op.
        Returns False if no such version exists.

        It names only a transaction it opens (row 449), as ``with_txn`` commits
        only one it opens: reached inside an open transaction, it joins it and
        the caller's name stands."""
        version = next(
            (v for v in self._versions if v.label == name), None)
        if version is None:
            return False
        doc = version.document
        opens = not self._in_txn

        def body() -> None:
            if opens:
                self.name_txn(f"restore version {name}")
            self.document = doc

        self.with_txn(body)
        return True

    def on_document_changed(self, callback: Callable[[Document], None]) -> None:
        """Register a callback invoked whenever the document changes."""
        self._listeners.append(callback)

    def on_filename_changed(self, callback: Callable[[str], None]) -> None:
        """Register a callback invoked whenever the filename changes."""
        self._filename_listeners.append(callback)

    def _notify(self) -> None:
        for listener in self._listeners:
            listener(self._document)
