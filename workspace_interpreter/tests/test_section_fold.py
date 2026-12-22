"""A library's section folds (SWATCHES.md, BRUSHES.md: a disclosure triangle
and the library's name; the fold is `collapsed` in `panel.open_libraries`).

Until 2026-12-22 nothing wrote that field: the web and the Mac folded by a flag
of their own, which the next draw of the panel forgot, and Windows drew no
header at all. The header's press is declared in the panel now, and a folded
section is laid out as its header alone.
"""
import copy
import json
import os

import pytest

from workspace_interpreter.effects import run_effects
from workspace_interpreter.panel_layout import layout_panel, render_plan
from workspace_interpreter.state_store import StateStore

_ROOT = os.path.join(os.path.dirname(__file__), "..", "..", "workspace")
with open(os.path.join(_ROOT, "workspace.json"), encoding="utf-8") as _f:
    BUNDLE = json.load(_f)

HEADER = 24


def _section(collapsed, **extra):
    return {"type": "disclosure", "label": "L", "bind": {"collapsed": collapsed}, **extra,
            "children": [{"type": "icon_button", "style": {"size": 16}},
                         {"type": "icon_button", "style": {"size": 16}}]}


def _rects(content, ctx, avail_w=200):
    return {tuple(r["path"]): r["rect"] for r in layout_panel({"content": content}, avail_w, 0, ctx)}


def test_a_folded_section_is_its_header_alone():
    column = {"type": "container", "children": [_section("shut"), {"type": "icon_button", "style": {"size": 16}}]}
    r = _rects(column, {"shut": True})
    assert r[(0,)]["h"] == HEADER and r[(1,)]["y"] == HEADER
    assert (0, 0) not in r and (0, 1) not in r


def test_an_open_section_is_the_control():
    for ctx in ({"shut": False}, {}, {"shut": None}):
        r = _rects(_section("shut"), ctx)
        assert r[(0,)]["y"] == HEADER and r[()]["h"] == HEADER + 32, ctx


def test_a_fold_that_is_said_outright_is_read():
    assert (0,) not in _rects(_section(True), {})
    assert (0,) in _rects(_section(False), {})
    assert (0,) in _rects(_section(1), {}), "a number is no fold"


def test_a_section_with_no_fold_is_open():
    section = _section("x")
    del section["bind"]
    assert (0,) in _rects(section, {"x": True})


def test_only_a_section_folds():
    column = {**_section("shut"), "type": "container"}
    assert (0,) in _rects(column, {"shut": True})


def test_a_folded_section_asks_for_no_width_in_a_row():
    row = {"type": "container", "layout": "row", "children": [_section("shut"), {"type": "icon_button", "style": {"size": 16}}]}
    assert _rects(row, {"shut": True})[(1,)]["x"] < _rects(row, {"shut": False})[(1,)]["x"]


PANELS = {
    "swatches_panel_content": ("swatch_libraries", "swatches", [{"name": "Red", "color": "#ff0000"}]),
    "brushes_panel_content": ("brush_libraries", "brushes", [{"name": "Round", "slug": "r", "type": "calligraphic"}]),
}


def _find(node, kind):
    if isinstance(node, dict):
        if node.get("type") == kind:
            return node
        node = list(node.values())
    return next((f for c in node if (f := _find(c, kind))), None) if isinstance(node, list) else None


def _ctx(panel_id, open_libraries):
    lib, items, rows = PANELS[panel_id]
    state = {k: copy.deepcopy(v.get("default")) for k, v in BUNDLE["panels"][panel_id]["state"].items()}
    return {"panel": {**state, "open_libraries": open_libraries},
            "data": {lib: {k: {"name": k.upper(), items: copy.deepcopy(rows)} for k in "ab"}}}


@pytest.mark.parametrize("panel_id", PANELS)
def test_a_shipped_library_folds_where_it_says(panel_id):
    panel = BUNDLE["panels"][panel_id]
    both = _ctx(panel_id, [{"id": "a", "collapsed": False}, {"id": "b", "collapsed": False}])
    one = _ctx(panel_id, [{"id": "a", "collapsed": True}, {"id": "b", "collapsed": False}])

    def tiles(ctx):
        plan = render_plan(panel, 228, 600, ctx)
        return [e["ctx"]["lib"]["id"] for e in plan["leaves"] if e["ctx"].get("lib")]

    assert set(tiles(both)) == {"a", "b"}
    assert tiles(one) == [t for t in tiles(both) if t == "b"]


@pytest.mark.parametrize("panel_id", PANELS)
def test_a_press_on_the_header_turns_its_own_entry_over(panel_id):
    section = _find(BUNDLE["panels"][panel_id]["content"], "disclosure")
    assert [b["event"] for b in section["behavior"]] == ["click"]
    start = [{"id": "a", "collapsed": False}, {"id": "b", "collapsed": True}]
    store = StateStore({})
    store.init_panel(panel_id, {"open_libraries": copy.deepcopy(start)})
    store.set_active_panel(panel_id)
    fold = lambda: [e["collapsed"] for e in store.get_panel(panel_id, "open_libraries")]
    for lib, want in (("b", [False, False]), ("a", [True, False]), ("a", [False, False]), ("b", [False, True])):
        run_effects(section["behavior"][0]["effects"], {"lib": {"id": lib}}, store)
        assert fold() == want, lib
    assert store.get_panel(panel_id, "open_libraries") == start
