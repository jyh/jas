from absl.testing import absltest

from document.document import Document
from geometry.element import Layer, Rect
from document.model import Model


class ModelTest(absltest.TestCase):

    def test_default_document(self):
        model = Model()
        self.assertTrue(model.filename.startswith("Untitled-"))
        self.assertEqual(len(model.document.layers), 1)

    def test_initial_document(self):
        model = Model(filename="Test")
        self.assertEqual(model.filename, "Test")

    def test_advance_next_untitled_past_avoids_collision(self):
        # File>New must not reuse an Untitled-N restored from a session.
        # advance_next_untitled_past (run on restore) pushes the counter past
        # the highest restored Untitled-N; it is forward-only and ignores
        # non-Untitled names. Mirrors the Rust / Swift / OCaml model tests.
        from document import model as model_mod
        from workspace.session import advance_next_untitled_past
        saved = model_mod._next_untitled
        try:
            model_mod._next_untitled = 1
            advance_next_untitled_past(["Untitled-1", "Untitled-3", "logo.svg"])
            self.assertEqual(model_mod._next_untitled, 4)  # past the max (3)
            self.assertEqual(Model().filename, "Untitled-4")  # next fresh name
            # Forward-only: a lower restored set does not move the counter back.
            advance_next_untitled_past(["Untitled-2"])
            self.assertEqual(model_mod._next_untitled, 5)
        finally:
            model_mod._next_untitled = saved

    def test_set_document_notifies(self):
        model = Model()
        received = []
        model.on_document_changed(lambda doc: received.append(len(doc.layers)))
        # Test setup write (no undo intent) -> the sanctioned non-asserting path.
        model.set_document_unbracketed(Document(layers=()))
        self.assertEqual(received, [0])

    def test_multiple_listeners(self):
        model = Model()
        a, b = [], []
        model.on_document_changed(lambda doc: a.append(len(doc.layers)))
        model.on_document_changed(lambda doc: b.append(len(doc.layers)))
        model.set_document_unbracketed(Document(layers=()))
        self.assertEqual(a, [0])
        self.assertEqual(b, [0])

    def test_listener_called_on_each_change(self):
        model = Model()
        count = []
        model.on_document_changed(lambda doc: count.append(len(doc.layers)))
        layer = Layer(children=(), name="L1")
        model.set_document_unbracketed(Document(layers=(layer,)))
        model.set_document_unbracketed(Document(layers=(layer, layer)))
        self.assertEqual(count, [1, 2])

    def test_immutability(self):
        model = Model()
        before = model.document
        model.set_document_unbracketed(Document(layers=()))
        after = model.document
        self.assertEqual(len(before.layers), 1)
        self.assertEqual(len(after.layers), 0)

    def test_filename(self):
        model = Model()
        self.assertTrue(model.filename.startswith("Untitled-"))
        model.filename = "drawing.jas"
        self.assertEqual(model.filename, "drawing.jas")

    def test_undo_redo(self):
        model = Model()
        self.assertFalse(model.can_undo)
        # An undoable edit through the self-bracketing chokepoint.
        model.edit_document(Document(layers=()))
        self.assertTrue(model.can_undo)
        self.assertFalse(model.can_redo)
        model.undo()
        self.assertEqual(len(model.document.layers), 1)
        self.assertTrue(model.can_redo)
        model.redo()
        self.assertEqual(len(model.document.layers), 0)

    def test_undo_clears_redo_on_new_edit(self):
        model = Model()
        layer = Layer(children=(), name="L1")
        model.edit_document(Document(layers=(layer,)))
        model.edit_document(Document(layers=(layer, layer)))
        model.undo()
        self.assertEqual(len(model.document.layers), 1)
        self.assertTrue(model.can_redo)
        model.edit_document(Document(layers=()))
        self.assertFalse(model.can_redo)

    def test_undo_empty_stack(self):
        model = Model()
        model.undo()
        self.assertEqual(len(model.document.layers), 1)

    def test_redo_empty_stack(self):
        model = Model()
        model.redo()
        self.assertEqual(len(model.document.layers), 1)

    # OP_LOG.md Increment 2: is_modified is the journal-head cursor
    # (journal_head != saved_journal_head), so undo back to the saved
    # point reads as not-modified.

    def test_is_modified_default_false(self):
        self.assertFalse(Model().is_modified)

    def test_is_modified_after_committed_edit(self):
        model = Model()
        model.edit_document(Document(layers=()))
        self.assertTrue(model.is_modified)

    def test_is_modified_false_after_undo_back_to_saved(self):
        model = Model()
        model.mark_saved()  # saved at journal_head 0
        model.edit_document(Document(layers=()))
        self.assertTrue(model.is_modified)
        model.undo()
        self.assertFalse(
            model.is_modified, "undo back to the saved point is not modified")
        model.redo()
        self.assertTrue(
            model.is_modified, "redo past the saved point is modified again")

    def test_is_modified_false_after_mark_saved(self):
        model = Model()
        model.edit_document(Document(layers=()))
        self.assertTrue(model.is_modified)
        model.mark_saved()
        self.assertFalse(model.is_modified)

    # OP_LOG.md Increment 2 (full journal): begin_txn/commit_txn build the
    # typed Transaction journal with deterministic txn-N ids + the no-op rule.

    def test_commit_journals_one_transaction_per_net_change(self):
        model = Model()
        model.with_txn(lambda: setattr(model, "document", Document(layers=())))
        self.assertEqual(len(model.journal), 1)
        self.assertEqual(model.journal_head, 1)
        self.assertEqual(model.journal[0].txn_id, "txn-0")

    def test_with_txn_inside_open_txn_joins_it_and_leaves_it_open(self):
        # Row 421: `with_txn` reached while a transaction is ALREADY open (an
        # action's `snapshot`, an outer bracket) joins it and leaves it open,
        # as `edit_document` does (`opened = not self._in_txn`). Mirrors
        # Swift's `modelWithTxnInsideAnOpenTransactionJoinsItAndLeavesItOpen`
        # and Rust's `with_txn_inside_open_txn_joins_it_and_leaves_it_open`.
        model = Model()
        start = model.document
        a = Document(layers=(Layer(children=(), name="A"),))
        ab = Document(
            layers=(Layer(children=(), name="A"), Layer(children=(), name="B"))
        )
        model.begin_txn()
        model.with_txn(lambda: model.set_document(a))
        self.assertTrue(
            model.in_txn,
            "the inner with_txn must leave its caller's transaction open",
        )
        model.edit_document(ab)
        model.commit_txn()
        self.assertEqual(
            len(model.journal), 1, "one outer bracket = one journal entry"
        )
        self.assertEqual(model.document, ab)
        model.undo()
        self.assertEqual(
            model.document, start, "one undo returns to before the outer bracket"
        )
        self.assertFalse(model.can_undo, "one outer bracket = one undo step")

    def test_no_op_transaction_is_not_journaled(self):
        model = Model()
        model.begin_txn()
        model.commit_txn()  # no edit
        self.assertEqual(len(model.journal), 0)
        self.assertEqual(model.journal_head, 0)
        self.assertFalse(model.can_undo)

    def test_journal_cursor_and_redo_tail_drop(self):
        model = Model()
        l = Layer(children=(), name="L1")
        model.with_txn(lambda: setattr(model, "document", Document(layers=(l,))))   # txn-0
        model.with_txn(lambda: setattr(model, "document", Document(layers=(l, l))))  # txn-1
        self.assertEqual([t.txn_id for t in model.journal], ["txn-0", "txn-1"])
        self.assertEqual(model.journal[1].parent, "txn-0")
        model.undo()
        self.assertEqual(model.journal_head, 1)
        # New commit after undo drops the redo tail and appends.
        model.with_txn(lambda: setattr(model, "document", Document(layers=())))
        self.assertEqual(len(model.journal), 2)
        self.assertEqual(model.journal[1].txn_id, "txn-2")
        self.assertFalse(model.can_redo)


class WriteChokepointTest(absltest.TestCase):
    """OP_LOG.md Increment 1 — the enforced write chokepoint. Mirrors the Rust
    ``set_document_outside_txn_panics`` test (jas_dioxus ``model.rs``) plus the
    three-way split: ``set_document`` asserts a txn is open, ``edit_document``
    self-brackets, ``set_document_unbracketed`` never asserts."""

    def test_set_document_outside_txn_raises(self):
        # The oracle: an undoable write with no open transaction trips the live
        # in_txn assert (Python asserts are active under pytest; stripped under
        # -O for production). Mirrors set_document_outside_txn_panics in Rust.
        model = Model()
        with self.assertRaises(AssertionError):
            model.set_document(Document(layers=()))

    def test_document_property_setter_outside_txn_raises(self):
        # The bare property setter routes to set_document, so it is the same
        # enforced undoable path — a bare assignment outside a txn also trips.
        model = Model()
        with self.assertRaises(AssertionError):
            model.document = Document(layers=())

    def test_set_document_inside_txn_succeeds(self):
        model = Model()
        model.begin_txn()
        model.set_document(Document(layers=()))  # legal: _in_txn is open
        model.commit_txn()
        self.assertEqual(len(model.document.layers), 0)

    def test_set_document_unbracketed_never_asserts(self):
        # Sanctioned non-undoable write: legal with no open transaction and it
        # does NOT advance the journal cursor (no undo step).
        model = Model()
        head = model.journal_head
        model.set_document_unbracketed(Document(layers=()))
        self.assertEqual(len(model.document.layers), 0)
        self.assertEqual(model.journal_head, head)
        self.assertFalse(model.can_undo)

    def test_edit_document_self_brackets_when_no_txn_open(self):
        # Standalone edit_document opens + commits its own one-step txn.
        model = Model()
        model.edit_document(Document(layers=()))
        self.assertEqual(len(model.journal), 1)
        self.assertEqual(model.journal_head, 1)
        self.assertTrue(model.can_undo)
        model.undo()
        self.assertEqual(len(model.document.layers), 1)

    def test_edit_document_joins_already_open_txn(self):
        # Nested inside a caller's bracket, edit_document does NOT open its own
        # txn — both writes land in the SAME single transaction (one undo step).
        model = Model()
        l = Layer(children=(), name="L1")
        model.begin_txn()
        model.edit_document(Document(layers=(l,)))
        model.edit_document(Document(layers=(l, l)))
        model.commit_txn()
        self.assertEqual(len(model.journal), 1)  # one transaction, not two
        model.undo()
        self.assertEqual(len(model.document.layers), 1)  # back to pre-gesture


class VersioningTest(absltest.TestCase):
    """Versioning labels (OP_LOG.md Increment 3a / VISION.md §6.9). Mirrors the
    four Rust Model versioning tests in jas_dioxus."""

    def test_label_version_stores_a_version_and_stamps_the_transaction(self):
        model = Model()
        a = Layer(children=(), name="A")
        model.with_txn(
            lambda: setattr(model, "document", Document(layers=(a,))))
        model.label_version("v1")

        self.assertEqual(len(model.versions), 1)
        self.assertEqual(model.versions[0].label, "v1")
        self.assertEqual(model.versions[0].journal_head, 1)
        # The label is stamped onto the committed transaction (serializes into
        # the journal artifact).
        self.assertEqual(model.journal[0].label, "v1")

    def test_restore_version_is_undoable_back_to_the_labeled_state(self):
        model = Model()
        a = Layer(children=(), name="A")
        b = Layer(children=(), name="B")
        model.with_txn(
            lambda: setattr(model, "document", Document(layers=(a,))))
        model.label_version("v1")
        # Edit past the version.
        model.with_txn(
            lambda: setattr(model, "document", Document(layers=(a, b))))
        self.assertEqual(len(model.document.layers), 2)

        self.assertTrue(model.restore_version("v1"))
        self.assertEqual(len(model.document.layers), 1,
                         "restored the labeled document")
        # Restore is an ordinary transaction on the linear timeline — undoable.
        self.assertTrue(model.can_undo)
        model.undo()
        self.assertEqual(len(model.document.layers), 2, "undo reverts restore")

    def test_restore_version_to_current_state_is_a_noop(self):
        model = Model()
        a = Layer(children=(), name="A")
        model.with_txn(
            lambda: setattr(model, "document", Document(layers=(a,))))
        model.label_version("v1")
        head = model.journal_head
        # Already at v1's state — restoring is a no-op (not journaled).
        self.assertTrue(model.restore_version("v1"))
        self.assertEqual(model.journal_head, head,
                         "no transaction for a no-op restore")

    def test_restore_version_names_the_transaction_it_opens(self):
        # Row 449: restore_version names only a transaction it opened, as
        # with_txn commits only one it opened: on its own it journals one
        # transaction named "restore version <name>". Mirrors the Swift and
        # Rust model tests.
        model = Model()
        a = Layer(children=(), name="A")
        b = Layer(children=(), name="B")
        model.with_txn(
            lambda: setattr(model, "document", Document(layers=(a,))))
        model.label_version("v1")
        model.with_txn(
            lambda: setattr(model, "document", Document(layers=(a, b))))
        before = len(model.journal)

        self.assertTrue(model.restore_version("v1"))
        self.assertEqual(len(model.journal), before + 1,
                         "one transaction for the restore")
        self.assertEqual(model.journal[-1].name, "restore version v1")

    def test_restore_version_inside_an_open_transaction_keeps_the_callers_name(self):
        # Row 449: reached inside an open transaction, restore_version joins
        # it and the caller's name stands. Mirrors the Swift and Rust model
        # tests.
        model = Model()
        a = Layer(children=(), name="A")
        b = Layer(children=(), name="B")
        model.with_txn(
            lambda: setattr(model, "document", Document(layers=(a,))))
        model.label_version("v1")
        model.with_txn(
            lambda: setattr(model, "document", Document(layers=(a, b))))
        before = len(model.journal)

        model.begin_txn()
        model.name_txn("outer")
        self.assertTrue(model.restore_version("v1"))
        model.commit_txn()

        self.assertEqual(len(model.document.layers), 1,
                         "restored the labeled document")
        self.assertEqual(len(model.journal), before + 1,
                         "the restore joined the open transaction")
        self.assertEqual(model.journal[-1].name, "outer",
                         "the caller's transaction keeps its name")

    def test_relabel_repoints_and_unknown_restore_returns_false(self):
        model = Model()
        a = Layer(children=(), name="A")
        b = Layer(children=(), name="B")
        model.with_txn(
            lambda: setattr(model, "document", Document(layers=(a,))))
        model.label_version("v1")
        model.with_txn(
            lambda: setattr(model, "document", Document(layers=(a, b))))
        model.label_version("v1")  # re-point to the new state

        self.assertEqual(len(model.versions), 1,
                         "re-label re-points, no duplicate")
        self.assertEqual(model.versions[0].journal_head, 2)
        self.assertFalse(model.restore_version("nope"),
                         "unknown version restore is a no-op false")


class EditingTargetTest(absltest.TestCase):
    """Test the mask-editor UI state on Model (OPACITY.md §Preview
    interactions)."""

    def test_defaults_to_content(self):
        # Default editing target is the document's normal content —
        # mask-editing mode is entered explicitly via the
        # MASK_PREVIEW click.
        from document.model import EditingTarget
        model = Model()
        self.assertEqual(model.editing_target, EditingTarget.content())
        self.assertFalse(model.editing_target.is_mask)

    def test_round_trips_through_mask_mode(self):
        from document.model import EditingTarget
        model = Model()
        model.editing_target = EditingTarget.mask([0, 2, 1])
        self.assertTrue(model.editing_target.is_mask)
        self.assertEqual(model.editing_target.mask_path, (0, 2, 1))
        model.editing_target = EditingTarget.content()
        self.assertFalse(model.editing_target.is_mask)
        self.assertIsNone(model.editing_target.mask_path)

    def test_defaults_to_no_mask_isolation(self):
        # Mask-isolation is entered explicitly via Alt-click on
        # MASK_PREVIEW. OPACITY.md §Preview interactions.
        model = Model()
        self.assertIsNone(model.mask_isolation_path)

    def test_mask_isolation_path_round_trips(self):
        model = Model()
        model.mask_isolation_path = (0, 3)
        self.assertEqual(model.mask_isolation_path, (0, 3))
        model.mask_isolation_path = None
        self.assertIsNone(model.mask_isolation_path)

    def test_abort_txn_reverts_focus_and_keeps_undo_remaps_aligned(self):
        from document.model import EditingTarget
        from document.op_apply import op_apply
        from geometry.element import Group, Layer, Mask, Rect
        def _masked(eid, x):
            return Rect(x=x, y=0.0, width=10.0, height=10.0, id=eid,
                        mask=Mask(subtree=Group(children=(Rect(x=0, y=0, width=5, height=5),)),
                                  clip=True, invert=False, disabled=False, linked=True))
        doc = Document(layers=(Layer(children=(_masked("a", 0), _masked("b", 20), _masked("c", 40)), name="L1"),))
        model = Model(document=doc)
        model.editing_target = EditingTarget.mask((0, 1))
        seen = []
        model.on_document_changed(lambda _doc: seen.append(model.editing_target.mask_path if model.editing_target.is_mask else None))
        # Step 1: committed delete_at((0, 0)) shifts b from (0, 1) -> (0, 0).
        model.begin_txn()
        op_apply(model, {"op": "delete_at", "path": [0, 0]})
        model.commit_txn()
        self.assertEqual(model.editing_target.mask_path, (0, 0))
        self.assertEqual(seen[-1], (0, 0), "L1: listener must see remapped editing_target")
        # Step 2: aborted insert_at((0,), 0) must revert editing_target to (0, 0)
        # and keep _undo_remaps aligned with _undo_stack.
        model.begin_txn()
        op_apply(model, {"op": "insert_at", "parent_path": [0], "index": 0, "element": _masked("ins", 5)})
        self.assertEqual(model.editing_target.mask_path, (0, 1))
        model.abort_txn()
        self.assertEqual(model.editing_target.mask_path, (0, 0), "M3: abort_txn must invert pending remaps")
        self.assertEqual(len(model._undo_remaps), len(model._undo_stack))
        # Step 3: undoing Step 1 must restore editing_target to (0, 1).
        model.undo()
        self.assertEqual(model.editing_target.mask_path, (0, 1), "M3: undo after abort must still remap")

    def test_plain_setter_refuses_unremapped_structural_write_with_open_focus(self):
        from dataclasses import replace
        from document.model import EditingTarget
        from geometry.element import Group, Mask, Rect, Text, Transform, TransformedElem

        def _masked(eid: str, x: float) -> Rect:
            m = Mask(
                subtree=Group(children=(Rect(x=0, y=0, width=5, height=5, id=f"m_{eid}"),)),
                clip=True, invert=False, disabled=False, linked=True,
            )
            return Rect(x=x, y=0, width=10, height=10, id=eid, mask=m)

        r0 = _masked("a", 0)
        r1 = _masked("b", 20)
        t2 = Text(x=40, y=10, content="Hi", font_size=12.0, id="t2")
        doc = Document(layers=(Layer(children=(r0, r1, t2), name="L1"),))
        model = Model(document=doc)
        model.editing_target = EditingTarget.mask((0, 1))

        # 1. Deleting a sibling via plain edit_document is refused.
        with self.assertRaises(AssertionError):
            model.edit_document(doc.delete_element((0, 0)))

        # 2. Inserting before the open focus path via plain edit_document is refused.
        with self.assertRaises(AssertionError):
            model.edit_document(doc.insert_element_after((0, 0), Rect(x=5, y=0, width=5, height=5)))

        # 3. Reordering siblings (moving id "b" to (0, 0)) via plain edit_document is refused.
        swapped = replace(doc, layers=(Layer(children=(r1, r0, t2), name="L1"),))
        with self.assertRaises(AssertionError):
            model.edit_document(swapped)

        # 4. Wrapping an open focus element in TransformedElem via plain edit_document is refused.
        wrapped = doc.replace_element(
            (0, 1),
            TransformedElem(child=r1, matrix=Transform.scale(2.0, 2.0), scale_strokes=True),
        )
        with self.assertRaises(AssertionError):
            model.edit_document(wrapped)

        # 5. Control: in-place property edit, pure end-append, and paste with
        # preserve_layers (appending to an existing layer AND creating a new
        # layer) are allowed without tripping the guard.
        model.edit_document(doc.replace_element((0, 1), replace(r1, x=25.0)))
        appended = replace(
            model.document,
            layers=(Layer(children=model.document.layers[0].children + (Rect(x=99, y=0, width=5, height=5),), name="L1"),),
        )
        model.edit_document(appended)
        self.assertEqual(len(model.document.layers[0].children), 4)
        pasted_new_layer = replace(
            model.document,
            layers=(
                Layer(children=model.document.layers[0].children + (Rect(x=120, y=0, width=5, height=5),), name="L1"),
                Layer(children=(Rect(x=10, y=10, width=5, height=5),), name="L2"),
            ),
        )
        model.edit_document(pasted_new_layer)
        self.assertEqual(len(model.document.layers), 2)
        self.assertEqual(model.editing_target.mask_path, (0, 1))
        # 6. ClearAll (e.g. revert) closes open focus cleanly.
        from document.op_apply import PathRemap
        model.edit_document_with_remap(doc, PathRemap.clear_all())
        self.assertFalse(model.editing_target.is_mask)

    def test_sync_viewport_size_first_report_888x900_keeps_pan_on_resize(self):
        # Row 915: a canvas whose first real size happens to equal the
        # construction-time default 888x900 must still count as measured so a
        # subsequent resize or repaint does not wipe the user's pan/zoom.
        from document.artboard import Artboard
        doc = Document(artboards=(Artboard(id="ab1", x=0.0, y=0.0, width=612.0, height=792.0),))
        model = Model(document=doc)
        self.assertFalse(model.viewport_measured)
        # Displace offset before the first positive report so centering is observed.
        model.view_offset_x = 99.0
        model.view_offset_y = 77.0
        # Zero and NaN reports must not mark the viewport measured or move pan.
        model.sync_viewport_size(0.0, 0.0)
        model.sync_viewport_size(float("nan"), 900.0)
        self.assertFalse(model.viewport_measured)
        self.assertEqual((model.view_offset_x, model.view_offset_y), (99.0, 77.0))
        # First positive report is 888x900: runs opening view (99, 77 -> 138, 54) and marks measured.
        model.sync_viewport_size(888.0, 900.0)
        self.assertTrue(model.viewport_measured)
        self.assertEqual((model.viewport_w, model.viewport_h), (888.0, 900.0))
        self.assertAlmostEqual(model.zoom_level, 1.0)
        self.assertAlmostEqual(model.view_offset_x, 138.0)
        self.assertAlmostEqual(model.view_offset_y, 54.0)
        # User zooms and pans.
        model.zoom_level = 2.5
        model.view_offset_x = -140.0
        model.view_offset_y = -65.0
        # Second report (resize) updates viewport dimensions only; pan/zoom hold.
        model.sync_viewport_size(1024.0, 768.0)
        self.assertEqual((model.viewport_w, model.viewport_h), (1024.0, 768.0))
        self.assertEqual((model.zoom_level, model.view_offset_x, model.view_offset_y), (2.5, -140.0, -65.0))
        # Third report back to 888x900 also leaves pan/zoom untouched.
        model.sync_viewport_size(888.0, 900.0)
        self.assertEqual((model.viewport_w, model.viewport_h), (888.0, 900.0))
        self.assertEqual((model.zoom_level, model.view_offset_x, model.view_offset_y), (2.5, -140.0, -65.0))


if __name__ == "__main__":
    absltest.main()
