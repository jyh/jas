"""Row 648: the Brushes panel shows what its menu says (BRUSHES.md §Panel body).

Until 2026-12-22 the menu's three sizes, List View and the five "Show ...
Brushes" rows wrote state that nothing drew from: every tile was 40 x 40, always
a tile, always every type. The panel is laid out here with each of them.
"""
import copy
import json
import os

import pytest

from workspace_interpreter.panel_layout import render_plan

_ROOT = os.path.join(os.path.dirname(__file__), "..", "..", "workspace")
with open(os.path.join(_ROOT, "workspace.json"), encoding="utf-8") as _f:
    BUNDLE = json.load(_f)
PANEL = BUNDLE["panels"]["brushes_panel_content"]
KINDS = ["calligraphic", "scatter", "art", "pattern", "bristle"]
BRUSHES = [{"name": k.title(), "slug": k[:3], "type": k} for k in KINDS]
OWN = {"open_libraries": [{"id": "a"}, {"id": "b"}], "view_mode": "thumbnail", "thumbnail_size": "small",
       "category_filter": KINDS, "selected_library": "a", "selected_brushes": ["art"]}


def _plan(**panel):
    ctx = {"panel": {**OWN, **panel}, "theme": BUNDLE["theme"],
           "data": {"brush_libraries": {k: {"name": k, "brushes": copy.deepcopy(BRUSHES)} for k in "ab"}}}
    return render_plan(PANEL, 228, 600, ctx)


def _kinds(plan, prefix):
    return [e["ctx"]["brush"]["type"] for e in plan["chrome"] if str(e["node"].get("id")).startswith(prefix)]


@pytest.mark.parametrize("size, w, h, across", [("small", 48, 16, 4), ("medium", 72, 24, 3), ("large", 96, 32, 2)])
def test_a_tile_has_the_size_the_menu_names(size, w, h, across):
    plan = _plan(thumbnail_size=size)
    tiles = [e["rect"] for e in plan["chrome"]]
    assert len(tiles) == 10
    assert {(r["w"], r["h"]) for r in tiles} == {(w, h)}
    assert sum(r["y"] == tiles[0]["y"] for r in tiles) == across
    # The drawing is the tile less its border.
    assert {(e["rect"]["w"], e["rect"]["h"]) for e in plan["leaves"] if e["node"]["type"] == "brush_preview"} == {(w - 2, h - 2)}


def test_list_view_draws_a_row_a_brush_and_no_tile():
    plan = _plan(view_mode="list")
    assert _kinds(plan, "bp_tile") == [] and _kinds(plan, "bp_row") == KINDS * 2
    assert not [e for e in plan["leaves"] if e["node"]["type"] == "brush_preview"]
    assert _kinds(_plan(), "bp_row") == [] and _kinds(_plan(), "bp_tile") == KINDS * 2


@pytest.mark.parametrize("view, prefix", [("thumbnail", "bp_tile"), ("list", "bp_row")])
def test_a_type_that_is_switched_off_is_not_drawn(view, prefix):
    assert _kinds(_plan(view_mode=view, category_filter=["bristle", "art"]), prefix) == ["art", "bristle"] * 2
    assert _kinds(_plan(view_mode=view, category_filter=[]), prefix) == []


def test_every_type_the_menu_shows_has_its_icon():
    items = [i["params"]["type"] for i in PANEL["menu"] if isinstance(i, dict) and i.get("action") == "toggle_brush_category"]
    assert sorted(items) == sorted(KINDS)
    assert not [k for k in KINDS if "brush_type_" + k not in BUNDLE["icons"]]


def _templates(node, out):
    if isinstance(node, dict):
        if str(node.get("id", "")).startswith(("bp_tile_", "bp_row_")):
            out[node["id"].split("_")[1]] = node
        for v in node.values():
            _templates(v, out)
    elif isinstance(node, list):
        for v in node:
            _templates(v, out)
    return out


def test_a_row_does_what_a_tile_does():
    t = _templates(PANEL["content"], {})
    assert set(t) == {"tile", "row"}
    assert t["tile"]["behavior"] == t["row"]["behavior"]
    assert t["tile"]["summary"] == t["row"]["summary"]


def test_a_row_is_highlighted_in_the_selected_library_only():
    from workspace_interpreter.expr import evaluate
    row = _templates(PANEL["content"], {})["row"]
    hi = [(e["ctx"]["lib"]["id"], e["ctx"]["brush"]["slug"]) for e in _plan(view_mode="list")["chrome"]
          if evaluate(row["bind"]["background"], e["ctx"]).value != "transparent"]
    assert hi == [("a", "art")]


def test_the_shared_previews_are_what_the_generator_writes():
    """`brush_preview/previews.json` is the law that Rust and Swift draw by."""
    import importlib.util
    root = os.path.join(_ROOT, "..")
    spec = importlib.util.spec_from_file_location("gen", os.path.join(root, "scripts", "gen_brush_preview_fixture.py"))
    gen = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(gen)
    with open(os.path.join(root, "test_fixtures", "brush_preview/previews.json"), encoding="utf-8") as f:
        on_disk = json.load(f)
    assert on_disk["box"] == gen.BOX and on_disk["_doc"] == gen.DOC
    assert on_disk["cases"] == json.loads(json.dumps([
        {"name": n, "brush": b, "expected": gen.preview(b)} for n, b in gen.cases()]))
    w, h = gen.BOX
    for c in on_disk["cases"]:
        for shape in (c["expected"] or {"polygons": [], "lines": []})["polygons"] + (c["expected"] or {}).get("lines", []):
            assert all(0 <= x <= w and 0 <= y <= h for x, y in shape), f"{c['name']} leaves the tile"
