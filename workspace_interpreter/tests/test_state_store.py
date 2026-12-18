"""Tests for the reactive state store."""

import pytest

from workspace_interpreter.state_store import StateStore


class TestGlobalState:
    def test_get_set(self):
        store = StateStore()
        store.set("x", 5)
        assert store.get("x") == 5

    def test_get_missing_returns_none(self):
        store = StateStore()
        assert store.get("missing") is None

    def test_init_from_defaults(self):
        store = StateStore({"x": 10, "y": "hello"})
        assert store.get("x") == 10
        assert store.get("y") == "hello"

    def test_subscribe_notified_on_change(self):
        store = StateStore({"x": 0})
        changes = []
        store.subscribe(["x"], lambda key, val: changes.append((key, val)))
        store.set("x", 42)
        assert changes == [("x", 42)]

    def test_subscribe_not_notified_for_other_keys(self):
        store = StateStore({"x": 0, "y": 0})
        changes = []
        store.subscribe(["x"], lambda key, val: changes.append((key, val)))
        store.set("y", 99)
        assert changes == []

    def test_subscribe_wildcard(self):
        store = StateStore({"a": 1, "b": 2})
        changes = []
        store.subscribe(None, lambda key, val: changes.append(key))
        store.set("a", 10)
        store.set("b", 20)
        assert changes == ["a", "b"]

    def test_no_notification_when_value_unchanged(self):
        store = StateStore({"x": 5})
        changes = []
        store.subscribe(["x"], lambda key, val: changes.append(key))
        store.set("x", 5)
        assert changes == []

    def test_get_all(self):
        store = StateStore({"a": 1, "b": 2})
        assert store.get_all() == {"a": 1, "b": 2}


class TestPanelState:
    def test_init_panel(self):
        store = StateStore()
        store.init_panel("color", {"mode": "hsb", "h": 0})
        assert store.get_panel("color", "mode") == "hsb"
        assert store.get_panel("color", "h") == 0

    def test_set_panel(self):
        store = StateStore()
        store.init_panel("color", {"mode": "hsb"})
        store.set_panel("color", "mode", "rgb")
        assert store.get_panel("color", "mode") == "rgb"

    def test_panel_scoping(self):
        store = StateStore()
        store.init_panel("color", {"mode": "hsb"})
        store.init_panel("swatches", {"mode": "grid"})
        assert store.get_panel("color", "mode") == "hsb"
        assert store.get_panel("swatches", "mode") == "grid"

    def test_set_active_panel(self):
        store = StateStore()
        store.init_panel("color", {"mode": "hsb"})
        store.init_panel("swatches", {"size": "small"})
        store.set_active_panel("color")
        assert store.get_active_panel_state() == {"mode": "hsb"}
        store.set_active_panel("swatches")
        assert store.get_active_panel_state() == {"size": "small"}

    def test_get_panel_missing_returns_none(self):
        store = StateStore()
        assert store.get_panel("nonexistent", "x") is None

    def test_destroy_panel(self):
        store = StateStore()
        store.init_panel("color", {"mode": "hsb"})
        store.destroy_panel("color")
        assert store.get_panel("color", "mode") is None

    def test_panel_state_persists_across_activation(self):
        store = StateStore()
        store.init_panel("color", {"mode": "hsb"})
        store.set_panel("color", "mode", "rgb")
        store.set_active_panel("color")
        assert store.get_panel("color", "mode") == "rgb"
        store.set_active_panel(None)
        store.set_active_panel("color")
        assert store.get_panel("color", "mode") == "rgb"

    def test_subscribe_panel_changes(self):
        store = StateStore()
        store.init_panel("color", {"h": 0})
        changes = []
        store.subscribe_panel("color", lambda key, val: changes.append((key, val)))
        store.set_panel("color", "h", 180)
        assert changes == [("h", 180)]


class TestToolState:
    """Phase 1 of PYTHON_TOOL_RUNTIME.md — tool-scoped state."""

    def test_init_tool_seeds_defaults(self):
        store = StateStore()
        store.init_tool("selection", {"mode": "idle", "count": 0})
        assert store.get_tool("selection", "mode") == "idle"
        assert store.get_tool("selection", "count") == 0

    def test_set_tool_auto_creates_namespace(self):
        store = StateStore()
        store.set_tool("pen", "mode", "drawing")
        assert store.has_tool("pen")
        assert store.get_tool("pen", "mode") == "drawing"

    def test_tool_scoping(self):
        store = StateStore()
        store.init_tool("rect", {"mode": "idle"})
        store.init_tool("line", {"mode": "drawing"})
        assert store.get_tool("rect", "mode") == "idle"
        assert store.get_tool("line", "mode") == "drawing"

    def test_destroy_tool_removes_scope(self):
        store = StateStore()
        store.init_tool("pen", {"mode": "idle"})
        assert store.has_tool("pen")
        store.destroy_tool("pen")
        assert not store.has_tool("pen")
        assert store.get_tool("pen", "mode") is None

    def test_eval_context_includes_tool_scope(self):
        store = StateStore()
        store.init_tool("selection", {"mode": "marquee"})
        ctx = store.eval_context()
        assert "tool" in ctx
        assert ctx["tool"]["selection"]["mode"] == "marquee"


class TestContextForEval:
    def test_eval_context(self):
        store = StateStore({"fill_color": "#ff0000"})
        store.init_panel("color", {"mode": "hsb"})
        store.set_active_panel("color")
        ctx = store.eval_context()
        assert ctx["state"]["fill_color"] == "#ff0000"
        assert ctx["panel"]["mode"] == "hsb"

    def test_eval_context_no_active_panel(self):
        store = StateStore({"x": 1})
        ctx = store.eval_context()
        assert ctx["state"]["x"] == 1
        assert ctx["panel"] == {}


class TestActiveDocumentSelection:
    """active_document.has_selection / selection_count / element_selection
    are populated from the document's canvas selection. Tests here model
    selection as a list of paths on _document["selection"]."""

    def test_no_document_yields_no_selection(self):
        store = StateStore()
        view = store._active_document_view()
        assert view["has_selection"] is False
        assert view["selection_count"] == 0
        assert view["element_selection"] == []

    def test_empty_selection_yields_no_selection(self):
        store = StateStore(document={"layers": [], "selection": []})
        view = store._active_document_view()
        assert view["has_selection"] is False
        assert view["selection_count"] == 0
        assert view["element_selection"] == []

    def test_missing_selection_key_yields_no_selection(self):
        store = StateStore(document={"layers": []})
        view = store._active_document_view()
        assert view["has_selection"] is False
        assert view["selection_count"] == 0
        assert view["element_selection"] == []

    def test_selection_count_matches_selection_length(self):
        store = StateStore(document={
            "layers": [],
            "selection": [(0,), (0, 2), (1, 0, 3)],
        })
        view = store._active_document_view()
        assert view["selection_count"] == 3
        assert view["has_selection"] is True

    def test_element_selection_returns_path_values(self):
        from workspace_interpreter.expr_types import Value, ValueType
        store = StateStore(document={
            "layers": [],
            "selection": [(0,), (0, 2)],
        })
        view = store._active_document_view()
        assert len(view["element_selection"]) == 2
        for entry in view["element_selection"]:
            assert isinstance(entry, Value)
            assert entry.type == ValueType.PATH
        assert view["element_selection"][0].value == (0,)
        assert view["element_selection"][1].value == (0, 2)

    def test_single_selected_element(self):
        store = StateStore(document={
            "layers": [],
            "selection": [(0,)],
        })
        view = store._active_document_view()
        assert view["has_selection"] is True
        assert view["selection_count"] == 1


class TestListPush:
    def test_push_to_front(self):
        store = StateStore()
        store.init_panel("color", {"recent": ["a", "b", "c"]})
        store.list_push("color", "recent", "d")
        assert store.get_panel("color", "recent") == ["d", "a", "b", "c"]

    def test_push_unique(self):
        store = StateStore()
        store.init_panel("color", {"recent": ["a", "b", "c"]})
        store.list_push("color", "recent", "b", unique=True)
        assert store.get_panel("color", "recent") == ["b", "a", "c"]

    def test_push_max_length(self):
        store = StateStore()
        store.init_panel("color", {"recent": ["a", "b", "c"]})
        store.list_push("color", "recent", "d", max_length=3)
        assert store.get_panel("color", "recent") == ["d", "a", "b"]

    def test_push_unique_and_max_length(self):
        store = StateStore()
        store.init_panel("color", {"recent": ["#aa", "#bb", "#cc"]})
        store.list_push("color", "recent", "#bb", unique=True, max_length=3)
        assert store.get_panel("color", "recent") == ["#bb", "#aa", "#cc"]


class TestDialogState:
    def test_init_dialog(self):
        store = StateStore()
        store.init_dialog("color_picker", {"h": 0, "s": 0, "color": "#ffffff"},
                          params={"target": "fill"})
        assert store.get_dialog_id() == "color_picker"
        assert store.get_dialog("h") == 0
        assert store.get_dialog("color") == "#ffffff"
        assert store.get_dialog_params() == {"target": "fill"}

    def test_get_set_dialog(self):
        store = StateStore()
        store.init_dialog("test", {"name": ""})
        store.set_dialog("name", "hello")
        assert store.get_dialog("name") == "hello"

    def test_get_dialog_missing_key_returns_none(self):
        store = StateStore()
        store.init_dialog("test", {"x": 1})
        assert store.get_dialog("nonexistent") is None

    def test_get_dialog_no_dialog_returns_none(self):
        store = StateStore()
        assert store.get_dialog("anything") is None
        assert store.get_dialog_id() is None
        assert store.get_dialog_params() is None

    def test_close_dialog(self):
        store = StateStore()
        store.init_dialog("test", {"x": 1}, params={"p": "v"})
        store.close_dialog()
        assert store.get_dialog_id() is None
        assert store.get_dialog("x") is None
        assert store.get_dialog_params() is None
        assert store.get_dialog_state() == {}

    def test_get_dialog_state_returns_copy(self):
        store = StateStore()
        store.init_dialog("test", {"a": 1, "b": 2})
        state = store.get_dialog_state()
        assert state == {"a": 1, "b": 2}
        state["a"] = 999  # mutating copy shouldn't affect store
        assert store.get_dialog("a") == 1

    def test_eval_context_includes_dialog(self):
        store = StateStore({"fill_color": "#ff0000"})
        store.init_dialog("test", {"h": 180, "s": 50})
        ctx = store.eval_context()
        assert ctx["state"]["fill_color"] == "#ff0000"
        assert ctx["dialog"]["h"] == 180
        assert ctx["dialog"]["s"] == 50

    def test_eval_context_includes_dialog_params(self):
        store = StateStore()
        store.init_dialog("test", {"x": 1}, params={"target": "fill"})
        ctx = store.eval_context()
        assert ctx["param"]["target"] == "fill"

    def test_eval_context_extra_param_overrides_dialog_params(self):
        """Extra context param takes precedence over dialog params."""
        store = StateStore()
        store.init_dialog("test", {"x": 1}, params={"target": "fill"})
        ctx = store.eval_context({"param": {"target": "stroke"}})
        assert ctx["param"]["target"] == "stroke"

    def test_dialog_absent_when_closed(self):
        store = StateStore({"x": 1})
        ctx = store.eval_context()
        assert "dialog" not in ctx

    def test_dialog_and_panel_coexist(self):
        """Dialog and panel namespaces are independent."""
        store = StateStore()
        store.init_panel("color", {"mode": "hsb"})
        store.set_active_panel("color")
        store.init_dialog("picker", {"h": 270})
        ctx = store.eval_context()
        assert ctx["panel"]["mode"] == "hsb"
        assert ctx["dialog"]["h"] == 270

    def test_init_dialog_replaces_previous(self):
        store = StateStore()
        store.init_dialog("first", {"x": 1})
        store.init_dialog("second", {"y": 2})
        assert store.get_dialog_id() == "second"
        assert store.get_dialog("x") is None
        assert store.get_dialog("y") == 2


class TestDialogPreviewSnapshot:
    """capture_dialog_snapshot copies the current value of every state
    key referenced by a dialog's preview_targets. Phase 0 supports
    only top-level state keys; deep paths (containing a dot) are
    silently skipped and will land alongside their first real
    consumer in Phase 8/9."""

    def test_dialog_snapshot_capture_and_get(self):
        store = StateStore({"left_indent": 12, "right_indent": 0})
        store.capture_dialog_snapshot({
            "dlg_left": "left_indent",
            "dlg_right": "right_indent",
        })
        snap = store.get_dialog_snapshot()
        assert snap == {"left_indent": 12, "right_indent": 0}
        assert store.has_dialog_snapshot()

    def test_dialog_snapshot_clear_drops_it(self):
        store = StateStore({"x": 1})
        store.capture_dialog_snapshot({"k": "x"})
        assert store.has_dialog_snapshot()
        store.clear_dialog_snapshot()
        assert not store.has_dialog_snapshot()
        assert store.get_dialog_snapshot() is None

    def test_dialog_snapshot_skips_deep_paths_for_phase0(self):
        store = StateStore({"flat": 1})
        store.capture_dialog_snapshot({
            "a": "flat",
            "b": "selection.deep.path",
        })
        snap = store.get_dialog_snapshot()
        assert "flat" in snap
        assert "selection.deep.path" not in snap


class TestDialogProperties:
    """Tests for get/set reactive properties on dialog state."""

    def test_get_property(self):
        """Variable with get expr computes value from sibling state."""
        store = StateStore()
        store.init_dialog("test", {"x": 10}, props={
            "doubled": {"get": "x * 2"},
        })
        assert store.get_dialog("x") == 10
        assert store.get_dialog("doubled") == 20

    def test_get_uses_current_state(self):
        """Getter re-evaluates when underlying state changes."""
        store = StateStore()
        store.init_dialog("test", {"x": 5}, props={
            "doubled": {"get": "x * 2"},
        })
        assert store.get_dialog("doubled") == 10
        store.set_dialog("x", 20)
        assert store.get_dialog("doubled") == 40

    def test_set_property(self):
        """Variable with set expr runs lambda and updates targets."""
        store = StateStore()
        store.init_dialog("test", {"color": "#ff0000"}, props={
            "r": {
                "get": "rgb_r(color)",
                "set": "fun v -> color <- rgb(v, rgb_g(color), rgb_b(color))",
            },
        })
        assert store.get_dialog("r") == 255
        store.set_dialog("r", 0)
        assert store.get_dialog("color") == "#000000"  # was #ff0000 (r=255,g=0,b=0), set r=0
        assert store.get_dialog("r") == 0

    def test_derived_chain(self):
        """Set h → updates color → reading r recomputes from new color."""
        store = StateStore()
        store.init_dialog("test", {"color": "#ff0000"}, props={
            "h": {
                "get": "hsb_h(color)",
                "set": "fun v -> color <- hsb(v, hsb_s(color), hsb_b(color))",
            },
            "r": {"get": "rgb_r(color)"},
            "c": {"get": "cmyk_c(color)"},
        })
        assert store.get_dialog("h") == 0  # red = hue 0
        store.set_dialog("h", 120)  # green
        color = store.get_dialog("color")
        assert color == "#00ff00"
        assert store.get_dialog("r") == 0
        assert store.get_dialog("c") == 100  # CMYK cyan for green

    def test_plain_var_no_props(self):
        """Variables without get/set behave as before."""
        store = StateStore()
        store.init_dialog("test", {"x": 5}, props={})
        assert store.get_dialog("x") == 5
        store.set_dialog("x", 10)
        assert store.get_dialog("x") == 10

    def test_get_only_readonly(self):
        """Variable with get but no set ignores writes."""
        store = StateStore()
        store.init_dialog("test", {"color": "#ff0000"}, props={
            "r": {"get": "rgb_r(color)"},
        })
        assert store.get_dialog("r") == 255
        store.set_dialog("r", 0)  # should be ignored
        assert store.get_dialog("r") == 255  # unchanged

    def test_set_with_let(self):
        """Setter using let for local bindings."""
        store = StateStore()
        store.init_dialog("test", {"color": "#ff0000"}, props={
            "bl": {
                "get": "rgb_b(color)",
                "set": "fun v -> let r = rgb_r(color) in let g = rgb_g(color) in color <- rgb(r, g, v)",
            },
        })
        store.set_dialog("bl", 128)
        # Original was #ff0000 (r=255, g=0, b=0), set bl=128
        assert store.get_dialog("color") == "#ff0080"


class TestActiveDocumentParagraphWrappers:
    """active_document.paragraph_wrappers exposes the nineteen Justification
    and Hyphenation dialog fields derived from selected paragraph wrappers."""

    def test_no_document_returns_all_nineteen_defaults(self):
        pw = StateStore()._active_document_view()["paragraph_wrappers"]
        assert len(pw) == 19
        assert pw["word_spacing_min"] == 80
        assert pw["word_spacing_desired"] == 100
        assert pw["word_spacing_max"] == 133
        assert pw["letter_spacing_min"] == 0
        assert pw["letter_spacing_desired"] == 0
        assert pw["letter_spacing_max"] == 0
        assert pw["glyph_scaling_min"] == 100
        assert pw["glyph_scaling_desired"] == 100
        assert pw["glyph_scaling_max"] == 100
        assert pw["auto_leading"] == 120
        assert pw["single_word_justify"] == "justify"
        assert pw["hyphenate"] is False
        assert pw["hyphenate_min_word"] == 6
        assert pw["hyphenate_min_before"] == 2
        assert pw["hyphenate_min_after"] == 2
        assert pw["hyphenate_limit"] == 0
        assert pw["hyphenate_zone"] == 0
        assert pw["hyphenate_bias"] == 0
        assert pw["hyphenate_capitalized"] is False

    def test_partial_document_falls_back_to_defaults(self):
        store = StateStore(document={"layers": [], "selection": [(0,)]})
        pw = store._active_document_view()["paragraph_wrappers"]
        assert len(pw) == 19
        assert pw["word_spacing_min"] == 80
        assert pw["hyphenate"] is False

    def test_agreement_and_mixed_selection_across_wrappers(self):
        import json
        from workspace_interpreter.state_store import _op_layer_on_path
        _op_layer_on_path()
        from document.document import Document, ElementSelection, Layer, Selection
        from geometry.element import Text
        from geometry.test_json import document_to_test_json
        from geometry.tspan import Tspan

        t = Text(
            x=0.0,
            y=0.0,
            content="onetwo",
            tspans=(
                Tspan(
                    id=0,
                    jas_role="paragraph",
                    jas_word_spacing_min=80.0,
                    jas_word_spacing_desired=95.0,
                    jas_hyphenate=True,
                ),
                Tspan(id=1, content="one"),
                Tspan(
                    id=2,
                    jas_role="paragraph",
                    # Absent word_spacing_min resolves to default 80 (int),
                    # agreeing numerically with 80.0 above.
                    jas_word_spacing_desired=110.0,
                    jas_hyphenate=True,
                ),
                Tspan(id=3, content="two"),
            ),
        )
        doc = Document(
            layers=(Layer(name="L1", children=(t,)),),
            selection=Selection((ElementSelection(path=(0, 0)),)),
        )
        store = StateStore(document=json.loads(document_to_test_json(doc)))
        pw = store._active_document_view()["paragraph_wrappers"]
        assert pw["word_spacing_min"] == 80.0
        assert pw["word_spacing_desired"] is None
        assert pw["hyphenate"] is True
        assert pw["hyphenate_min_word"] == 6
        assert pw["single_word_justify"] == "justify"


class TestActiveDocumentIsModified:
    """active_document.is_modified and active_document.any_modified reflect
    the store's held Model's is_modified state (False when no document or no
    Model is held, False on an unedited document, and False after undoing back
    to the saved point)."""

    def _rect_store(self) -> StateStore:
        import json
        from workspace_interpreter.state_store import _op_layer_on_path
        _op_layer_on_path()
        from document.document import Document, ElementSelection, Layer, Selection
        from geometry.element import Rect
        from geometry.test_json import document_to_test_json

        doc = Document(
            layers=(Layer(name="L1", children=(Rect(x=0.0, y=0.0, width=10.0, height=10.0),)),),
            selection=Selection((ElementSelection(path=(0, 0)),)),
        )
        return StateStore(document=json.loads(document_to_test_json(doc)))

    def test_no_document_reads_false(self):
        view = StateStore()._active_document_view()
        assert view["is_modified"] is False
        assert view["any_modified"] is False

    def test_unedited_document_reads_false_with_and_without_held_model(self):
        store = self._rect_store()
        view = store._active_document_view()
        assert view["is_modified"] is False
        assert view["any_modified"] is False
        # Even once a Model is held (before any edit), both must still read False.
        store._held_model()
        view_with_model = store._active_document_view()
        assert view_with_model["is_modified"] is False
        assert view_with_model["any_modified"] is False

    def test_an_edit_counts_before_its_transaction_is_committed(self):
        # The layer holds the last op's transaction open (row 531): until
        # 2026-12-18 the document read unmodified until the next snapshot.
        store = self._rect_store()
        store.apply_op({"op": "select_element", "path": [0, 0]})
        assert store._active_document_view()["is_modified"] is False, "a selection is no edit"
        store.apply_op({"op": "set_document_setup_field", "field": "bleed_top", "value": 12.0})
        assert store._held_model().in_txn, "CONTROL: the edit's transaction is still open"
        view = store._active_document_view()
        assert (view["is_modified"], view["any_modified"]) == (True, True)
        # Undone with nothing committed, and then another selection: no edit is left.
        store.apply_op({"op": "undo"})
        assert store._held_model().in_txn, "CONTROL: undo leaves it open here"
        assert store._active_document_view()["is_modified"] is False
        store.apply_op({"op": "select_rect", "x": 90, "y": 90, "width": 1, "height": 1, "extend": False})
        assert store._active_document_view()["selection_count"] == 0, "CONTROL: the selection moved"
        assert store._active_document_view()["is_modified"] is False

    def test_edited_document_reads_true_and_undo_to_saved_point_reads_false(self):
        store = self._rect_store()
        store._held_model()
        store.apply_op({"op": "set_document_setup_field", "field": "bleed_top", "value": 12.0})
        store._held_model().commit_txn()
        view_edited = store._active_document_view()
        assert view_edited["is_modified"] is True
        assert view_edited["any_modified"] is True

        store.apply_op({"op": "undo"})
        view_undone = store._active_document_view()
        assert view_undone["is_modified"] is False
        assert view_undone["any_modified"] is False
