"""Tests for the effects interpreter."""

import json
import os

import pytest

from workspace_interpreter.state_store import StateStore
from workspace_interpreter.effects import run_effects


class TestSetEffect:
    def test_set_single(self):
        store = StateStore({"x": 0})
        run_effects([{"set": {"x": "5"}}], {}, store)
        assert store.get("x") == 5

    def test_set_string_value(self):
        store = StateStore({"name": ""})
        run_effects([{"set": {"name": '"hello"'}}], {}, store)
        assert store.get("name") == "hello"

    def test_set_from_expression(self):
        store = StateStore({"a": 10, "b": 0})
        run_effects([{"set": {"b": "state.a"}}], {}, store)
        assert store.get("b") == 10

    def test_set_color(self):
        store = StateStore({"fill_color": None})
        run_effects([{"set": {"fill_color": "#ff0000"}}], {}, store)
        assert store.get("fill_color") == "#ff0000"

    def test_set_null(self):
        store = StateStore({"x": 5})
        run_effects([{"set": {"x": "null"}}], {}, store)
        assert store.get("x") is None

    # Phase 1 — scope-routed set targets.

    def test_set_routes_tool_scope(self):
        store = StateStore()
        store.init_tool("selection", {"mode": "idle"})
        run_effects([{"set": {"tool.selection.mode": "'marquee'"}}], {}, store)
        assert store.get_tool("selection", "mode") == "marquee"

    def test_set_strips_leading_dollar(self):
        store = StateStore()
        store.init_tool("rect", {})
        run_effects([{"set": {"$tool.rect.mode": "'drawing'"}}], {}, store)
        assert store.get_tool("rect", "mode") == "drawing"

    def test_set_routes_state_scope(self):
        store = StateStore({"foo": 0})
        run_effects([{"set": {"state.foo": "7"}}], {}, store)
        assert store.get("foo") == 7

    def test_bare_key_writes_global(self):
        store = StateStore({"bar": 0})
        run_effects([{"set": {"bar": "9"}}], {}, store)
        assert store.get("bar") == 9

    def test_set_routes_panel_scope(self):
        store = StateStore()
        store.init_panel("color", {"mode": "hsb"})
        store.set_active_panel("color")
        run_effects([{"set": {"panel.mode": "'rgb'"}}], {}, store)
        assert store.get_panel("color", "mode") == "rgb"

    def test_set_tool_auto_creates_namespace_via_effect(self):
        store = StateStore()
        run_effects([{"set": {"tool.new_tool.flag": "true"}}], {}, store)
        assert store.has_tool("new_tool")
        assert store.get_tool("new_tool", "flag") is True

    def test_set_yaml_literals_kept_as_themselves(self):
        """A non-string YAML literal in ``set:`` (bool, number, null) is stored
        as itself rather than evaluated via ``str(value)`` (which turned ``True``
        and ``False`` into null). String values are still evaluated as
        expressions, with no bare-identifier fallback (matching Rust's ``set:``)."""
        store = StateStore({
            "fill_on_top": False,
            "stroke_profile_flipped": True,
            "count": 0,
            "ratio": 0.0,
            "nothing": "was_set",
            "computed": 0,
            "bare_unknown": "was_set",
        })
        run_effects([
            {"set": {"fill_on_top": True}},
            {"set": {"stroke_profile_flipped": False}},
            {"set": {"count": 42, "ratio": 3.5, "nothing": None}},
            {"set": {"computed": "state.count + 1", "bare_unknown": "artboard"}},
        ], {}, store)
        assert store.get("fill_on_top") is True
        assert store.get("stroke_profile_flipped") is False
        assert store.get("count") == 42 and not isinstance(store.get("count"), bool)
        assert store.get("ratio") == 3.5
        assert store.get("nothing") is None
        assert store.get("computed") == 43
        assert store.get("bare_unknown") is None

    def test_set_yaml_literals_kept_as_themselves_with_schema(self):
        """Schema-driven ``set:`` branch applies the same rule: non-string YAML
        literals are kept as themselves, and string values are evaluated as
        expressions without a bare-identifier fallback."""
        from workspace_interpreter.schema import load_schema_from_dict
        schema = load_schema_from_dict({
            "fill_on_top": {"type": "bool", "default": False},
            "stroke_profile_flipped": {"type": "bool", "default": True},
            "count": {"type": "number", "default": 10},
            "computed": {"type": "number", "default": 0},
            "bare_unknown": {"type": "string", "default": "init", "nullable": True},
        })
        store = StateStore({
            "fill_on_top": False,
            "stroke_profile_flipped": True,
            "count": 10,
            "computed": 0,
            "bare_unknown": "init",
        })
        diags: list = []
        run_effects([
            {"set": {
                "fill_on_top": True,
                "stroke_profile_flipped": False,
                "count": 42,
                "computed": "state.count + 1",
                "bare_unknown": "artboard",
            }},
        ], {}, store, schema=schema, diagnostics=diags)
        assert store.get("fill_on_top") is True
        assert store.get("stroke_profile_flipped") is False
        assert store.get("count") == 42 and not isinstance(store.get("count"), bool)
        assert store.get("computed") == 11
        assert store.get("bare_unknown") is None
        assert diags == []


class TestToggleEffect:
    def test_toggle_true_to_false(self):
        store = StateStore({"flag": True})
        run_effects([{"toggle": "flag"}], {}, store)
        assert store.get("flag") is False

    def test_toggle_false_to_true(self):
        store = StateStore({"flag": False})
        run_effects([{"toggle": "flag"}], {}, store)
        assert store.get("flag") is True


class TestSwapEffect:
    def test_swap(self):
        store = StateStore({"a": "#ff0000", "b": "#00ff00"})
        run_effects([{"swap": ["a", "b"]}], {}, store)
        assert store.get("a") == "#00ff00"
        assert store.get("b") == "#ff0000"


class TestStrokeDashedCheckboxToggle:
    """Spec pin for the Stroke panel's Dashed-Line checkbox (and the
    identically-shaped Link-scales / Flip-profile toggles). The canonical
    authoring pattern is a paired write:

        - set_panel_state: { key: <field>,  value: "not panel.<field>" }
        - set:            { stroke_<field>: "not state.stroke_<field>" }

    `set_panel_state` toggles the PANEL scope (drives the widget's
    `checked` binding); `set` toggles the GLOBAL scope (drives the
    apply-to-selection subscription). The two scopes are independent and
    each read is the pre-click value, so both flip in lockstep — the
    checkbox must toggle BOTH ways, not latch on. This is the executable
    meaning the active ports (Rust/Swift) must conform to: their panel
    eval-context must expose the live `state.stroke_dashed` so the
    `not state.stroke_dashed` read is the current value, not a stale
    default. See DASH_ALIGN.md / stroke.yaml Row 5."""

    _EFFECTS = [
        {"set_panel_state": {"key": "dashed", "value": "not panel.dashed"}},
        {"set": {"stroke_dashed": "not state.stroke_dashed"}},
    ]

    def _store(self):
        store = StateStore({"stroke_dashed": False})
        store.init_panel("stroke_panel_content", {"dashed": False})
        store.set_active_panel("stroke_panel_content")
        return store

    def test_first_click_turns_dashing_on(self):
        store = self._store()
        run_effects(self._EFFECTS, {}, store)
        assert store.get_panel("stroke_panel_content", "dashed") is True
        assert store.get("stroke_dashed") is True

    def test_second_click_turns_dashing_off(self):
        # The regression: the checkbox must be un-checkable. A second
        # click has to clear both scopes back to False.
        store = self._store()
        run_effects(self._EFFECTS, {}, store)  # on
        run_effects(self._EFFECTS, {}, store)  # off
        assert store.get_panel("stroke_panel_content", "dashed") is False
        assert store.get("stroke_dashed") is False


class TestLinkedArrowheadScaleMirror:
    """Spec pin for the Stroke panel's linked arrowhead-scale mirror
    (stroke.yaml Row 8). The two scale combo boxes carry a `commit`
    behavior that, WHEN `panel.link_arrowhead_scale` is true, writes the
    edited scale's value onto the OTHER scale — both the panel scope
    (drives the widget) and the global scope (drives apply-to-selection):

        - event: commit
          effects:
            - if:
                condition: "panel.link_arrowhead_scale"
                then:
                  - set_panel_state: { key: end_arrowhead_scale,
                                       value: "panel.start_arrowhead_scale" }
                  - set: { stroke_end_arrowhead_scale:
                             "panel.start_arrowhead_scale" }

    The native two-way bind already wrote the EDITED scale (panel +
    global) before the behavior runs, so the mirror reads the just-
    committed `panel.<edited>_arrowhead_scale` and copies it across. When
    unlinked the guard is false and the other scale is untouched — the
    two scales stay independent (the default). This is the executable
    meaning both active ports must conform to (Rust runs it via the
    combo commit-behavior hook; Swift is pending — see residuals)."""

    # The START combo's commit behavior effects (mirror onto END).
    _START_MIRROR = [
        {"if": {
            "condition": "panel.link_arrowhead_scale",
            "then": [
                {"set_panel_state": {"key": "end_arrowhead_scale",
                                     "value": "panel.start_arrowhead_scale"}},
                {"set": {"stroke_end_arrowhead_scale":
                         "panel.start_arrowhead_scale"}},
            ],
        }},
    ]
    # The END combo's commit behavior effects (mirror onto START).
    _END_MIRROR = [
        {"if": {
            "condition": "panel.link_arrowhead_scale",
            "then": [
                {"set_panel_state": {"key": "start_arrowhead_scale",
                                     "value": "panel.end_arrowhead_scale"}},
                {"set": {"stroke_start_arrowhead_scale":
                         "panel.end_arrowhead_scale"}},
            ],
        }},
    ]

    def _store(self, linked):
        # Globals seeded at the default 100; panel scope mirrors them.
        store = StateStore({
            "stroke_start_arrowhead_scale": 100,
            "stroke_end_arrowhead_scale": 100,
        })
        store.init_panel("stroke_panel_content", {
            "start_arrowhead_scale": 100,
            "end_arrowhead_scale": 100,
            "link_arrowhead_scale": linked,
        })
        store.set_active_panel("stroke_panel_content")
        return store

    def _commit(self, store, field, value):
        # Simulate the native two-way bind: the edited scale lands in
        # both the panel and the global scope before the mirror runs.
        store.set_panel("stroke_panel_content", field, value)
        store.set(f"stroke_{field}", value)

    def test_linked_start_edit_moves_both(self):
        store = self._store(linked=True)
        self._commit(store, "start_arrowhead_scale", 200)
        run_effects(self._START_MIRROR, {}, store)
        assert store.get_panel("stroke_panel_content", "end_arrowhead_scale") == 200
        assert store.get("stroke_end_arrowhead_scale") == 200
        # The edited scale is unchanged.
        assert store.get_panel("stroke_panel_content", "start_arrowhead_scale") == 200
        assert store.get("stroke_start_arrowhead_scale") == 200

    def test_linked_end_edit_moves_both(self):
        store = self._store(linked=True)
        self._commit(store, "end_arrowhead_scale", 75)
        run_effects(self._END_MIRROR, {}, store)
        assert store.get_panel("stroke_panel_content", "start_arrowhead_scale") == 75
        assert store.get("stroke_start_arrowhead_scale") == 75

    def test_unlinked_start_edit_is_independent(self):
        store = self._store(linked=False)
        self._commit(store, "start_arrowhead_scale", 200)
        run_effects(self._START_MIRROR, {}, store)
        # The other scale stays at its own value.
        assert store.get_panel("stroke_panel_content", "end_arrowhead_scale") == 100
        assert store.get("stroke_end_arrowhead_scale") == 100


class TestLinkedArrowheadScaleBundle:
    """The mirror above is authored in the shipped bundle, not just in
    the test — both scale combos must carry the `commit` behavior so the
    ports actually run it. Red before the stroke.yaml edit, green after."""

    def _panel(self, workspace_path):
        from workspace_interpreter.loader import load_workspace, find_element_by_id
        data = load_workspace(workspace_path)
        return data["panels"]["stroke_panel_content"], find_element_by_id

    def _mirror_target(self, widget):
        # The single if-guarded then-branch's set_panel_state key names
        # the OTHER scale the widget mirrors onto.
        assert widget is not None
        behavior = widget.get("behavior") or []
        commit = [b for b in behavior if b.get("event") == "commit"]
        assert commit, "scale combo must carry a commit behavior"
        effects = commit[0].get("effects") or []
        guard = effects[0]["if"]
        assert guard["condition"] == "panel.link_arrowhead_scale"
        then = guard["then"]
        return then[0]["set_panel_state"]["key"]

    def test_start_combo_mirrors_onto_end(self, workspace_path):
        panel, find = self._panel(workspace_path)
        w = find(panel, "stk_start_arrowhead_scale")
        assert self._mirror_target(w) == "end_arrowhead_scale"

    def test_end_combo_mirrors_onto_start(self, workspace_path):
        panel, find = self._panel(workspace_path)
        w = find(panel, "stk_end_arrowhead_scale")
        assert self._mirror_target(w) == "start_arrowhead_scale"


class TestStrokeSyncDoesNotClobberLinkFlag:
    """Regression pin (LINKSCALE feature 2): the selection -> panel
    refresh (`sync_stroke_panel_from_selection`) mirrors only the baked
    stroke WEIGHT / cap / join into the panel. It must NOT touch the
    UI-only `link_arrowhead_scale` flag — otherwise editing a scale
    (which re-runs the refresh) would drop the chain highlight. The
    reference never wrote the flag; this locks that in."""

    def test_sync_leaves_link_flag_untouched(self):
        from workspace_interpreter.effects import sync_stroke_panel_from_selection

        class _Stroke:
            width = 3.0
            linecap = None
            linejoin = None

        class _Doc:
            selection = []

        class _Model:
            document = _Doc()
            default_stroke = _Stroke()

        store = StateStore()
        store.init_panel("stroke_panel_content", {"link_arrowhead_scale": True})
        store.set_active_panel("stroke_panel_content")
        sync_stroke_panel_from_selection(store, _Model())
        assert store.get_panel(
            "stroke_panel_content", "link_arrowhead_scale") is True


class TestStrokeSyncReflectsArrowheads:
    """ARROWSCALE (JYH 2026-07-25): the selection -> panel refresh mirrors the
    arrowhead SHAPE / SCALE / ALIGN into the panel, exactly like weight / cap /
    join. JYH's repro at the true layer: the head renders the element's scale,
    so the Scale field must show that same scale or the head is a size the
    panel never displayed and committing the shown value silently jumps it."""

    def test_sync_reflects_arrowhead_scale_shape_align(self):
        from workspace_interpreter.effects import sync_stroke_panel_from_selection

        class _Enum:
            def __init__(self, value):
                self.value = value

        class _Stroke:
            width = 5.0
            linecap = None
            linejoin = None
            start_arrow = _Enum("simple_arrow")
            end_arrow = _Enum("circle")
            start_arrow_scale = 50.0
            end_arrow_scale = 175.0
            arrow_align = _Enum("center_at_end")

        class _El:
            stroke = _Stroke()

        class _Sel:
            path = [0, 0]

        class _Doc:
            selection = [_Sel()]

            def get_element(self, path):
                return _El()

        class _Model:
            document = _Doc()
            default_stroke = None

        store = StateStore()
        store.init_panel("stroke_panel_content", {})
        store.set_active_panel("stroke_panel_content")
        sync_stroke_panel_from_selection(store, _Model())
        gp = lambda k: store.get_panel("stroke_panel_content", k)
        assert gp("start_arrowhead") == "simple_arrow"
        assert gp("end_arrowhead") == "circle"
        # The heart of the repro: DISPLAYED scale IS the element's scale.
        assert gp("start_arrowhead_scale") == 50.0
        assert gp("end_arrowhead_scale") == 175.0
        assert gp("arrow_align") == "center_at_end"


class TestIncrementDecrement:
    def test_increment(self):
        store = StateStore({"count": 5})
        run_effects([{"increment": {"key": "count", "by": 3}}], {}, store)
        assert store.get("count") == 8

    def test_decrement(self):
        store = StateStore({"count": 5})
        run_effects([{"decrement": {"key": "count", "by": 2}}], {}, store)
        assert store.get("count") == 3

    def test_increment_default_by_1(self):
        store = StateStore({"count": 0})
        run_effects([{"increment": {"key": "count"}}], {}, store)
        assert store.get("count") == 1


class TestIfEffect:
    def test_if_true_branch(self):
        store = StateStore({"flag": True, "result": ""})
        run_effects([{
            "if": {
                "condition": "state.flag",
                "then": [{"set": {"result": '"yes"'}}],
                "else": [{"set": {"result": '"no"'}}],
            }
        }], {}, store)
        assert store.get("result") == "yes"

    def test_if_false_branch(self):
        store = StateStore({"flag": False, "result": ""})
        run_effects([{
            "if": {
                "condition": "state.flag",
                "then": [{"set": {"result": '"yes"'}}],
                "else": [{"set": {"result": '"no"'}}],
            }
        }], {}, store)
        assert store.get("result") == "no"

    def test_if_no_else(self):
        store = StateStore({"flag": False, "result": "unchanged"})
        run_effects([{
            "if": {
                "condition": "state.flag",
                "then": [{"set": {"result": '"changed"'}}],
            }
        }], {}, store)
        assert store.get("result") == "unchanged"


class TestSetPanelState:
    def test_set_panel_state(self):
        store = StateStore()
        store.init_panel("color", {"mode": "hsb"})
        store.set_active_panel("color")
        run_effects([{
            "set_panel_state": {"key": "mode", "value": '"rgb"'}
        }], {}, store)
        assert store.get_panel("color", "mode") == "rgb"


class TestListPushEffect:
    def test_list_push(self):
        store = StateStore()
        store.init_panel("color", {"recent": ["a", "b"]})
        store.set_active_panel("color")
        run_effects([{
            "list_push": {
                "target": "panel.recent",
                "value": '"c"',
                "unique": True,
                "max_length": 10,
            }
        }], {}, store)
        assert store.get_panel("color", "recent") == ["c", "a", "b"]


class TestRecentColoursArePerDocument:
    """`set_active_color` pushes the colour onto ONE per-document list,
    `active_document.recent_colors`, which both the Color and the Swatches
    panels read. Until 2026-10-12 it pushed onto `panel.recent_colors`, the
    ACTIVE panel's scope: a menu dispatch (no active panel) dropped it, a call
    from Swatches landed it in the Swatches scope, and the two panels kept two
    lists, while every description said "per-document".
    """

    @staticmethod
    def _push(store, value, **kw):
        run_effects([{"list_push": {"target": "active_document.recent_colors",
                                    "value": value, **kw}}], {}, store)

    @staticmethod
    def _recent(store):
        return store.eval_context({})["active_document"]["recent_colors"]

    def test_an_empty_store_has_an_empty_list(self):
        assert self._recent(StateStore()) == []

    def test_a_push_lands_with_no_active_panel(self):
        store = StateStore()
        self._push(store, '"#112233"')
        assert self._recent(store) == ["#112233"]

    def test_unique_moves_to_front_and_max_length_caps(self):
        # The repeat first lands while the list is SHORT: once the list is
        # full, a duplicate falls off the end under max_length, so a push
        # that ignored `unique` would read the same there.
        store = StateStore()
        self._push(store, '"#000001"', unique=True, max_length=3)
        self._push(store, '"#000002"', unique=True, max_length=3)
        self._push(store, '"#000001"', unique=True, max_length=3)
        assert self._recent(store) == ["#000001", "#000002"]
        store = StateStore()
        for c in ["#000001", "#000002", "#000003"]:
            self._push(store, f'"{c}"', unique=True, max_length=3)
        assert self._recent(store) == ["#000003", "#000002", "#000001"]
        self._push(store, '"#000001"', unique=True, max_length=3)
        assert self._recent(store) == ["#000001", "#000003", "#000002"]
        self._push(store, '"#000004"', unique=True, max_length=3)
        assert self._recent(store) == ["#000004", "#000001", "#000003"]

    def test_every_entry_is_one_form_so_unique_dedupes_across_routes(self):
        # The apps' native commits pushed bare `rrggbb` while the YAML route
        # pushed `#rrggbb`, so `unique` kept both spellings of one colour.
        # Every entry is `#rrggbb`, lowercase (runtime_contexts.yaml).
        store = StateStore()
        self._push(store, '"AbCdEf"', unique=True, max_length=10)
        assert self._recent(store) == ["#abcdef"]
        self._push(store, '"#ABCDEF"', unique=True, max_length=10)
        assert self._recent(store) == ["#abcdef"]

    def test_the_list_is_readable_by_index(self):
        from workspace_interpreter.expr import evaluate
        store = StateStore()
        self._push(store, '"#abcdef"')
        assert evaluate("active_document.recent_colors.0", store.eval_context({})).value == "#abcdef"
        assert evaluate("active_document.recent_colors.1", store.eval_context({})).value is None

    def test_another_document_property_is_not_a_target(self):
        # Only `recent_colors` is a writable document list; any other
        # `active_document.*` target writes nothing and is reported.
        store = StateStore()
        diagnostics: list = []
        run_effects([{"list_push": {"target": "active_document.selection_count",
                                    "value": "1"}}], {}, store, diagnostics=diagnostics)
        assert self._recent(store) == []
        assert any("active_document.selection_count" in str(d) for d in diagnostics), diagnostics

    def test_set_active_color_from_the_menu_keeps_its_recent_colour(self, workspace_path):
        from workspace_interpreter.loader import load_workspace
        ws = load_workspace(workspace_path)
        store = StateStore()
        store.set("fill_on_top", True)
        run_effects([{"dispatch": {"action": "set_active_color",
                                   "params": {"color": '"#112233"'}}}],
                    {}, store, actions=ws["actions"])
        assert store.get("fill_color") == "#112233"
        assert self._recent(store) == ["#112233"]


class TestListToggleEffect:
    """`list_toggle: { target, value }` -- set membership, the checkbox primitive
    (council Q3.2). It had NO test in this reference until the engine door
    needed the Layers type filter to run, so these arms are its spec.
    Each arm uses its own store: toggling twice in one fixture is the
    identity, which a no-op also satisfies.
    """

    @staticmethod
    def _toggle(initial, value, active="layers", target="panel.type_filter"):
        store = StateStore()
        store.init_panel("layers", {} if initial is None else {"type_filter": initial})
        if active:
            store.set_active_panel(active)
        run_effects([{"list_toggle": {"target": target, "value": value}}], {}, store)
        return store.get_panel("layers", "type_filter")

    def test_an_absent_value_is_appended_at_the_end(self):
        # A set, not a most-recently-used list: `list_push` prepends; this
        # appends, so the order is stable.
        assert self._toggle(["path", "rect"], '"text"') == ["path", "rect", "text"]

    def test_a_present_value_is_removed_and_the_rest_keep_their_order(self):
        assert self._toggle(["path", "rect", "text"], '"rect"') == ["path", "text"]

    def test_only_the_first_occurrence_is_removed(self):
        # Python's list.remove. A port that removes EVERY occurrence agrees
        # with this on every list the UI can build, and differs here.
        assert self._toggle(["path", "rect", "path"], '"path"') == ["rect", "path"]

    def test_a_missing_key_starts_an_empty_list(self):
        assert self._toggle(None, '"path"') == ["path"]

    def test_a_non_list_value_is_replaced_by_a_one_item_list(self):
        assert self._toggle("path", '"rect"') == ["rect"]

    def test_the_value_is_an_expression(self):
        store = StateStore()
        store.init_panel("layers", {"type_filter": []})
        store.set_active_panel("layers")
        run_effects([{"list_toggle": {"target": "panel.type_filter", "value": "param.t"}}],
                    {"param": {"t": "group"}}, store)
        assert store.get_panel("layers", "type_filter") == ["group"]

    def test_no_active_panel_is_a_no_op(self):
        assert self._toggle(["path"], '"rect"', active=None) == ["path"]

    def test_a_target_outside_panel_is_a_no_op(self):
        assert self._toggle(["path"], '"rect"', target="state.type_filter") == ["path"]


class TestListToggleKeyed:
    """`list_toggle: { target, value, key, insert }` -- membership over a list
    of keyed OBJECTS (the Brushes panel's `open_libraries`, `{id, collapsed}`).
    Without `key` an entry whose other fields differ from the value never
    matches, so a whole-value toggle cannot close an open library. With `key`,
    an item is a member when `item[key] == value`; the item added is
    `{key: value}` with the YAML-literal `insert` fields beside it. Design:
    the 2026-10-28 jas brush-library design, A.1. Each arm has its own store.
    """

    @staticmethod
    def _toggle(initial, value, insert=None, key="id"):
        store = StateStore()
        store.init_panel("brushes", {"open_libraries": initial})
        store.set_active_panel("brushes")
        spec = {"target": "panel.open_libraries", "value": value, "key": key}
        if insert is not None:
            spec["insert"] = insert
        run_effects([{"list_toggle": spec}], {}, store)
        return store.get_panel("brushes", "open_libraries")

    def test_an_absent_key_appends_the_keyed_item_with_insert(self):
        got = self._toggle([{"id": "a", "collapsed": True}], '"b"', {"collapsed": False})
        assert got == [{"id": "a", "collapsed": True}, {"id": "b", "collapsed": False}]

    def test_a_present_key_is_removed_whatever_its_other_fields(self):
        # The stale-field direction: `collapsed` differs from `insert`, and a
        # whole-value compare would APPEND a second "a" here.
        got = self._toggle([{"id": "a", "collapsed": True}, {"id": "b", "collapsed": False}],
                           '"a"', {"collapsed": False})
        assert got == [{"id": "b", "collapsed": False}]

    def test_only_the_first_keyed_match_is_removed(self):
        # As the unkeyed form (Python's list.remove).
        got = self._toggle([{"id": "a"}, {"id": "b"}, {"id": "a", "x": 1}], '"a"')
        assert got == [{"id": "b"}, {"id": "a", "x": 1}]

    def test_without_insert_the_item_is_the_key_alone(self):
        assert self._toggle([], '"a"') == [{"id": "a"}]

    def test_the_key_wins_over_the_same_field_in_insert(self):
        assert self._toggle([], '"a"', {"id": "zzz", "collapsed": False}) == [
            {"id": "a", "collapsed": False}]

    def test_a_non_object_item_never_matches(self):
        assert self._toggle(["a", {"id": "a"}], '"a"') == ["a"]

    def test_insert_is_a_literal_not_an_expression(self):
        got = self._toggle([], '"a"', {"label": "param.x"})
        assert got == [{"id": "a", "label": "param.x"}]

    def test_the_unkeyed_form_still_compares_whole_values(self):
        # The control: the same list and value WITHOUT `key` appends, which is
        # the defect the keyed form exists to fix.
        store = StateStore()
        store.init_panel("brushes", {"open_libraries": [{"id": "a", "collapsed": True}]})
        store.set_active_panel("brushes")
        run_effects([{"list_toggle": {"target": "panel.open_libraries", "value": '"a"'}}], {}, store)
        assert store.get_panel("brushes", "open_libraries") == [{"id": "a", "collapsed": True}, "a"]


def _list_flip_cases():
    path = os.path.join(os.path.dirname(__file__), "..", "..", "test_fixtures",
                        "algorithms", "list_flip.json")
    with open(path, encoding="utf-8") as f:
        return json.load(f)


@pytest.mark.parametrize("case", _list_flip_cases(), ids=lambda c: c["name"])
def test_list_toggle_flips_a_field_of_the_keyed_entry(case):
    """`list_toggle: { target, value, key, flip }`: the entry stays and one of
    its fields is turned over (a library's section folds). Shared corpus."""
    args = case["args"]
    store = StateStore()
    store.init_panel("brushes", {"open_libraries": args["list"]})
    before = json.dumps(args["list"])
    run_effects([{"list_toggle": {"target": "panel.open_libraries", "panel": "brushes",
                                  "value": "param.id", "key": args["key"], "flip": args["flip"]}}],
                {"param": {"id": args["value"]}}, store)
    got = store.get_panel("brushes", "open_libraries")
    # `True == 1` in Python, so the comparison is of the written JSON.
    assert json.dumps(got, sort_keys=True) == json.dumps(case["expected"], sort_keys=True)
    assert json.dumps(args["list"]) == before, "the list that was read is not written to"


# `select: { target, list, scope, scope_value, mode }` -- the tile-selection
# effect (Swatches library tiles). It had NO test in this reference until the
# engine door needed a library swatch's tap to run, so these rows are its
# spec, and the Rust and Swift runners replay them row for row. Each row has
# its own store. Columns: name, initial list (None = key absent), initial
# scope (None = key absent), the spec's extra keys, the event modifiers,
# whether the panel is active, the list after, the scope after.
_SEL = {"target": "param.t", "list": "sel", "scope": "lib", "scope_value": "param.s"}
SELECT_ROWS = [
    ("single: a plain click replaces the list", [1, 2], "a", {}, {}, True, [4], "a"),
    ("single: an empty list gets the target", [], "a", {}, {}, True, [4], "a"),
    ("a NEW scope sets it and restarts the list, even under ctrl", [1, 2], "b", {}, {"ctrl": True}, True,
     [4], "a"),
    ("a missing scope key is a new scope", [1, 2], None, {}, {"shift": True}, True, [4], "a"),
    ("ctrl: an absent target is appended", [1, 2], "a", {}, {"ctrl": True}, True, [1, 2, 4], "a"),
    ("ctrl: a present target is removed, order kept", [4, 1, 2], "a", {}, {"ctrl": True}, True, [1, 2], "a"),
    # Every occurrence, unlike `list_toggle`, which removes only the first.
    ("ctrl: a present target is removed EVERY time it occurs", [4, 1, 4], "a", {}, {"ctrl": True}, True,
     [1], "a"),
    ("meta toggles as ctrl does", [1, 4], "a", {}, {"meta": True}, True, [1], "a"),
    ("shift: an int range from the FIRST entry up", [2, 9], "a", {}, {"shift": True}, True, [2, 3, 4], "a"),
    ("shift: an int range from the first entry DOWN", [6], "a", {}, {"shift": True}, True, [4, 5, 6], "a"),
    ("shift beats ctrl", [2], "a", {}, {"shift": True, "ctrl": True}, True, [2, 3, 4], "a"),
    ("shift with no anchor is a single select", [], "a", {}, {"shift": True}, True, [4], "a"),
    ("an explicit mode ignores the modifiers", [1], "a", {"mode": "toggle"}, {"shift": True}, True, [1, 4], "a"),
    ("an unknown mode is a single select", [1], "a", {"mode": "sideways"}, {}, True, [4], "a"),
    ("a non-list value is read as empty", "x", "a", {}, {"ctrl": True}, True, [4], "a"),
    ("no scope key: the scope is never read or written", [1], "zz", {"scope": ""}, {"ctrl": True}, True,
     [1, 4], "zz"),
    ("no list key: a no-op", [1], "a", {"list": ""}, {}, True, [1], "a"),
    ("no active panel: a no-op", [1], "a", {}, {}, False, [1], "a"),
]


class TestSelectEffect:
    @pytest.mark.parametrize(
        "name, initial, scope, extra, event, active, want_list, want_scope", SELECT_ROWS,
        ids=[r[0] for r in SELECT_ROWS])
    def test_row(self, name, initial, scope, extra, event, active, want_list, want_scope):
        store = StateStore()
        defaults = {}
        if initial is not None:
            defaults["sel"] = initial
        if scope is not None:
            defaults["lib"] = scope
        store.init_panel("swatches", defaults)
        if active:
            store.set_active_panel("swatches")
        run_effects([{"select": {**_SEL, **extra}}], {"param": {"t": 4, "s": "a"}, "event": event}, store)
        assert store.get_panel("swatches", "sel") == want_list
        assert store.get_panel("swatches", "lib") == want_scope

    def test_the_rows_are_pairwise_distinct_cases(self):
        # A table's power is in its probes: two rows with the same inputs
        # would be one row counted twice.
        keys = [repr(r[1:6]) for r in SELECT_ROWS]
        assert len(set(keys)) == len(keys)


class TestListPopEffect:
    def test_pop_removes_last_element(self):
        store = StateStore()
        store.init_panel("layers", {"isolation_stack": [{"id": "a"}, {"id": "b"}]})
        store.set_active_panel("layers")
        run_effects([{"pop": "panel.isolation_stack"}], {}, store)
        assert store.get_panel("layers", "isolation_stack") == [{"id": "a"}]

    def test_pop_empty_list_is_noop(self):
        store = StateStore()
        store.init_panel("layers", {"isolation_stack": []})
        store.set_active_panel("layers")
        run_effects([{"pop": "panel.isolation_stack"}], {}, store)
        assert store.get_panel("layers", "isolation_stack") == []

    def test_pop_single_element_leaves_empty(self):
        store = StateStore()
        store.init_panel("layers", {"isolation_stack": [{"id": "x"}]})
        store.set_active_panel("layers")
        run_effects([{"pop": "panel.isolation_stack"}], {}, store)
        assert store.get_panel("layers", "isolation_stack") == []

    def test_pop_global_list(self):
        store = StateStore({"my_stack": [1, 2, 3]})
        run_effects([{"pop": "my_stack"}], {}, store)
        assert store.get("my_stack") == [1, 2]


class TestDispatchEffect:
    def test_dispatch_runs_action_effects(self):
        store = StateStore({"x": 0})
        actions = {
            "set_x_to_42": {
                "effects": [{"set": {"x": "42"}}]
            }
        }
        run_effects([{"dispatch": "set_x_to_42"}], {}, store, actions=actions)
        assert store.get("x") == 42

    def test_a_dispatch_param_that_is_a_bare_identifier_is_its_own_name(self):
        """`params: {target: artboard}` means the STRING "artboard": a bare
        identifier that evaluates to null is its own name. A null from a PATH
        stays null, a path that resolves keeps its value, and a YAML literal
        (`copy: true`) is that value. This is Rust's `dispatch_param_value`
        and Swift's dispatch; the reference evaluated `str(v)`, so 125 bare
        words in the bundle (`cap: butt`, `tool: selection`) dispatched null
        and `copy: true` (`str(True)` is "True") did too."""
        store = StateStore({"five": 5})
        actions = {"zz_take": {"effects": [{"set": {
            "got": "param.target", "dotted": "param.dotted",
            "known": "param.known", "flag": "param.flag",
        }}]}}
        run_effects([{"dispatch": {"action": "zz_take", "params": {
            "target": "artboard",
            "dotted": "state.zz_absent",
            "known": "state.five",
            "flag": True,
        }}}], {}, store, actions=actions)
        assert store.get("got") == "artboard"
        assert store.get("dotted") is None
        assert store.get("known") == 5
        assert store.get("flag") is True

    def test_dispatch_param_preserves_path_value(self):
        """A dispatch param evaluating to a PATH (such as ``nav_after[1]`` from
        ``tree_row_range`` in ``layers_nav_down`` / ``layers_nav_up``) must be
        encoded as a ``__path__`` marker so the dispatched action reads it back
        as a PATH, matching Rust's ``dispatch_param_value`` (``value_to_json``).
        Without ``_stored``, ``_eval`` unwrapped ``Value.PATH`` to a bare Python
        tuple ``(1, 0)``, which ``Value.from_python`` in the callee turned into
        the string ``"(1, 0)"``, making ``as_path(param.path)`` return null."""
        store = StateStore({"got_path": None, "got_idx0": None, "got_list": None})
        store.init_panel("layers", {"sel": []})
        store.set_active_panel("layers")
        rows = [{"path": [1]}, {"path": [1, 0]}, {"path": [0]}]
        actions = {
            "zz_take_path": {
                "effects": [
                    {"set_panel_state": {"panel": "layers", "key": "sel", "value": "[as_path(param.path)]"}},
                    {"set": {
                        "got_path": "as_path(param.path).id",
                        "got_idx0": "as_path(param.path).indices[0]",
                        "got_list": "as_path(param.paths[0]).id",
                    }},
                ]
            }
        }
        run_effects(
            [
                {"let": {"nav_after": "tree_row_range(rows, path(1), rows[rows.length - 1].path)"}},
                {"dispatch": {
                    "action": "zz_take_path",
                    "params": {
                        "path": "nav_after[1]",
                        "paths": "[path(2, 3)]",
                    },
                }},
            ],
            {"rows": rows},
            store,
            actions=actions,
        )
        assert store.get_panel("layers", "sel") == [{"__path__": [1, 0]}]
        assert store.get("got_path") == "1.0"
        assert store.get("got_idx0") == 1
        assert store.get("got_list") == "2.3"


class TestMultipleEffects:
    def test_sequential_effects(self):
        store = StateStore({"a": 0, "b": 0})
        run_effects([
            {"set": {"a": "10"}},
            {"set": {"b": "state.a"}},
        ], {}, store)
        assert store.get("a") == 10
        assert store.get("b") == 10


class TestOpenDialogEffect:
    """Tests for the open_dialog effect."""

    SIMPLE_DIALOG = {
        "simple": {
            "summary": "Simple",
            "modal": True,
            "state": {
                "name": {"type": "string", "default": ""},
            },
            "content": {"type": "container"},
        }
    }

    COLOR_PICKER_DIALOG = {
        "color_picker": {
            "summary": "Select Color",
            "modal": True,
            "params": {
                "target": {"type": "enum", "values": ["fill", "stroke"]},
            },
            "state": {
                "h": {"type": "number", "default": 0},
                "s": {"type": "number", "default": 0},
                "b": {"type": "number", "default": 100},
                "color": {"type": "color", "default": "#ffffff"},
            },
            "init": {
                "color": 'if param.target == "fill" then state.fill_color else state.stroke_color',
                "h": "hsb_h(dialog.color)",
                "s": "hsb_s(dialog.color)",
                "b": "hsb_b(dialog.color)",
            },
            "content": {"type": "container"},
        }
    }

    def test_open_dialog_sets_defaults(self):
        store = StateStore()
        run_effects(
            [{"open_dialog": {"id": "simple"}}],
            {}, store, dialogs=self.SIMPLE_DIALOG,
        )
        assert store.get_dialog_id() == "simple"
        assert store.get_dialog("name") == ""

    def test_open_dialog_with_params(self):
        store = StateStore({"fill_color": "#ff0000", "stroke_color": "#0000ff"})
        run_effects(
            [{"open_dialog": {"id": "color_picker",
                              "params": {"target": '"fill"'}}}],
            {}, store, dialogs=self.COLOR_PICKER_DIALOG,
        )
        assert store.get_dialog_id() == "color_picker"
        assert store.get_dialog("color") == "#ff0000"

    def test_open_dialog_runs_init(self):
        store = StateStore({"fill_color": "#00ff00", "stroke_color": "#0000ff"})
        run_effects(
            [{"open_dialog": {"id": "color_picker",
                              "params": {"target": '"fill"'}}}],
            {}, store, dialogs=self.COLOR_PICKER_DIALOG,
        )
        # hsb_h("#00ff00") = 120
        assert store.get_dialog("h") == 120
        assert store.get_dialog("s") == 100
        assert store.get_dialog("b") == 100

    def test_open_dialog_init_references_dialog_state(self):
        """Init expressions that reference dialog.* (e.g. h: hsb_h(dialog.color))."""
        store = StateStore({"fill_color": "#ff0000", "stroke_color": "#0000ff"})
        run_effects(
            [{"open_dialog": {"id": "color_picker",
                              "params": {"target": '"stroke"'}}}],
            {}, store, dialogs=self.COLOR_PICKER_DIALOG,
        )
        # dialog.color should be stroke_color = #0000ff
        assert store.get_dialog("color") == "#0000ff"
        # hsb_h("#0000ff") = 240
        assert store.get_dialog("h") == 240

    def test_open_dialog_param_expression_resolved(self):
        """Param values can be expressions referencing state."""
        store = StateStore({"fill_color": "#ff0000", "stroke_color": "#0000ff"})
        run_effects(
            [{"open_dialog": {"id": "color_picker",
                              "params": {"target": '"fill"'}}}],
            {}, store, dialogs=self.COLOR_PICKER_DIALOG,
        )
        assert store.get_dialog_params() == {"target": "fill"}

    def test_open_dialog_no_state_section(self):
        """Dialog with no state section should still open."""
        dialogs = {
            "confirm": {
                "summary": "Confirm",
                "modal": True,
                "content": {"type": "container"},
            }
        }
        store = StateStore()
        run_effects(
            [{"open_dialog": {"id": "confirm"}}],
            {}, store, dialogs=dialogs,
        )
        assert store.get_dialog_id() == "confirm"


class TestCloseDialogEffect:
    def test_close_dialog_clears_state(self):
        store = StateStore()
        store.init_dialog("test", {"x": 1}, params={"p": "v"})
        run_effects([{"close_dialog": None}], {}, store)
        assert store.get_dialog_id() is None
        assert store.get_dialog("x") is None

    def test_close_dialog_with_id(self):
        store = StateStore()
        store.init_dialog("test", {"x": 1})
        run_effects([{"close_dialog": "test"}], {}, store)
        assert store.get_dialog_id() is None

    def test_open_then_close(self):
        dialogs = {
            "simple": {
                "summary": "S",
                "state": {"name": {"type": "string", "default": ""}},
                "content": {"type": "container"},
            }
        }
        store = StateStore()
        run_effects([{"open_dialog": {"id": "simple"}}], {}, store, dialogs=dialogs)
        assert store.get_dialog_id() == "simple"
        run_effects([{"close_dialog": None}], {}, store)
        assert store.get_dialog_id() is None
        assert store.get_dialog_state() == {}


class TestDialogPreviewSnapshot:
    """open_dialog captures a snapshot of every state key referenced by
    the dialog's preview_targets. close_dialog restores from the
    snapshot unless first cleared by clear_dialog_snapshot (which OK
    actions emit in Phase 8/9). Phase 0 supports only top-level state
    keys; deep paths defer to Phase 8/9."""

    def test_open_dialog_captures_preview_snapshot(self):
        dialogs = {
            "para_indent": {
                "summary": "Indents",
                "state": {
                    "left": {"type": "number", "default": 0},
                    "right": {"type": "number", "default": 0},
                },
                "preview_targets": {
                    "left": "left_indent",
                    "right": "right_indent",
                },
                "content": {"type": "container"},
            }
        }
        store = StateStore({"left_indent": 12, "right_indent": 0})
        run_effects([{"open_dialog": {"id": "para_indent"}}], {}, store, dialogs=dialogs)
        snap = store.get_dialog_snapshot()
        assert snap == {"left_indent": 12, "right_indent": 0}

    def test_open_dialog_without_preview_targets_no_snapshot(self):
        dialogs = {
            "plain": {
                "summary": "Plain",
                "state": {"name": {"type": "string", "default": ""}},
                "content": {"type": "container"},
            }
        }
        store = StateStore()
        run_effects([{"open_dialog": {"id": "plain"}}], {}, store, dialogs=dialogs)
        assert not store.has_dialog_snapshot()

    def test_close_dialog_restores_from_snapshot(self):
        dialogs = {
            "para_indent": {
                "summary": "Indents",
                "state": {"left": {"type": "number", "default": 0}},
                "preview_targets": {"left": "left_indent"},
                "content": {"type": "container"},
            }
        }
        store = StateStore({"left_indent": 12})
        run_effects([{"open_dialog": {"id": "para_indent"}}], {}, store, dialogs=dialogs)
        # Simulate Preview live-applying an edit
        store.set("left_indent", 99)
        # Cancel restores
        run_effects([{"close_dialog": None}], {}, store)
        assert store.get("left_indent") == 12
        assert store.get_dialog_id() is None
        assert not store.has_dialog_snapshot()

    def test_clear_dialog_snapshot_prevents_restore(self):
        dialogs = {
            "para_indent": {
                "summary": "Indents",
                "state": {"left": {"type": "number", "default": 0}},
                "preview_targets": {"left": "left_indent"},
                "content": {"type": "container"},
            }
        }
        store = StateStore({"left_indent": 12})
        run_effects([{"open_dialog": {"id": "para_indent"}}], {}, store, dialogs=dialogs)
        store.set("left_indent", 99)
        # OK action equivalent: clear snapshot, then close
        run_effects([
            {"clear_dialog_snapshot": None},
            {"close_dialog": None},
        ], {}, store)
        assert store.get("left_indent") == 99
        assert store.get_dialog_id() is None


class TestDialogWithGlobalEffects:
    """Test that dialog effects work alongside global effects (set, etc.)."""

    def test_set_from_dialog_state(self):
        """An effect sequence that opens a dialog, then sets global state from dialog."""
        dialogs = {
            "picker": {
                "summary": "Pick",
                "state": {"color": {"type": "color", "default": "#aabbcc"}},
                "content": {"type": "container"},
            }
        }
        store = StateStore({"fill_color": None})
        # Open dialog
        run_effects([{"open_dialog": {"id": "picker"}}], {}, store, dialogs=dialogs)
        assert store.get_dialog("color") == "#aabbcc"
        # Set global state from dialog state
        run_effects([{"set": {"fill_color": "dialog.color"}}], {}, store)
        assert store.get("fill_color") == "#aabbcc"
