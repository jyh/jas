"""The Brushes panel's clicks, its hint, the title and the first name of Brush
Options, and which selections their brushes draw: the shared cases of
``test_fixtures/brush_panel/cases.json``, read by Rust and Swift too."""
import json
import os

import pytest

from workspace_interpreter.expr import evaluate, evaluate_text
from workspace_interpreter.state_store import StateStore
from workspace_interpreter.tests.store_docs import (
    Color, Group, Layer, LineTo, MoveTo, Path, Rect, Stroke, store_doc)
from workspace_interpreter.widget_event import _run_behaviors

_ROOT = os.path.join(os.path.dirname(__file__), "..", "..")
with open(os.path.join(_ROOT, "test_fixtures", "brush_panel", "cases.json"), encoding="utf-8") as _f:
    CORPUS = json.load(_f)
with open(os.path.join(_ROOT, "workspace", "workspace.json"), encoding="utf-8") as _f:
    BUNDLE = json.load(_f)
PANEL = BUNDLE["panels"]["brushes_panel_content"]
DIALOG = BUNDLE["dialogs"]["brush_options"]
KINDS = ["calligraphic", "scatter", "art", "pattern", "bristle"]


def _libs(brushes=None):
    return {"lib": {"name": "Lib", "brushes": CORPUS["library"] if brushes is None else brushes}}


def _find(node, want):
    if isinstance(node, dict):
        if str(node.get("id", "")).startswith(want):
            return node
        node = list(node.values())
    if isinstance(node, list):
        for v in node:
            got = _find(v, want)
            if got:
                return got
    return None


def _data(case_brushes=None, **param):
    return {"data": {"brush_libraries": _libs(case_brushes)}, "param": {"library": "lib", **param}}


@pytest.mark.parametrize("tile", ["bp_tile_", "bp_row_"])
@pytest.mark.parametrize("c", CORPUS["clicks"], ids=lambda c: c["name"])
def test_a_click_picks_and_paints(c, tile):
    store = StateStore({"stroke_brush": "lib/none"})
    store.set_data_path("brush_libraries", _libs())
    store.init_panel("brushes_panel_content", {
        "selected_library": "lib", "selected_brushes": c["picked"],
        "category_filter": c.get("shown", KINDS)})
    store.set_active_panel("brushes_panel_content")
    brush = next(b for b in CORPUS["library"] if b["slug"] == c["on"])
    behaviors = [b for b in _find(PANEL["content"], tile)["behavior"] if b["event"] == "click"]
    dispatched = []
    mods = {k: k == c["held"] for k in ("shift", "ctrl", "meta", "alt")}
    ran = _run_behaviors(behaviors, None, store, {"actions": {
        "apply_brush_to_selection": {"effects": [{"probe": "param.brush_slug"}]}},
        "platform_effects": {"probe": lambda value, ctx, store: dispatched.append(value)}},
        scope={"lib": {"id": "lib"}, "brush": brush}, event=mods)
    assert store.get_panel("brushes_panel_content", "selected_brushes") == c["picks"]
    assert store.get("stroke_brush") == ("lib/" + c["on"] if c["paints"] else "lib/none")
    assert (ran, len(dispatched)) == ((2, 1) if c["paints"] else (1, 0))


@pytest.mark.parametrize("c", CORPUS["names"], ids=lambda c: ", ".join(c["beside"]) or "empty library")
def test_a_new_brush_has_a_name(c):
    ctx = _data([{"slug": n, "name": n} for n in c["beside"]], mode="create", brush_slug=None)
    assert evaluate(DIALOG["init"]["brush_name"], ctx).value == c["name"]


@pytest.mark.parametrize("c", CORPUS["titles"], ids=lambda c: c["title"])
def test_the_title_says_what_is_edited(c):
    said = evaluate_text(DIALOG["title"], _data(mode=c["mode"], brush_slug=c["brush_slug"]))
    assert (said or DIALOG["summary"]) == c["title"]


@pytest.mark.parametrize("c", CORPUS["empty"], ids=str)
def test_the_panel_says_that_no_brush_matches(c):
    hint = _find(PANEL["content"], "bp_none_shown")
    ctx = {**_data(), "panel": {"category_filter": c["shown"], "open_libraries": [{"id": i} for i in c["open"]]}}
    assert evaluate(hint["bind"]["visible"], ctx).to_bool() is c["says"]


def _element(said, x=0.0):
    if isinstance(said, list):
        return Group(children=tuple(_element(s, 60.0 * i) for i, s in enumerate(said)))
    if said in ("rect", "bare"):
        return Rect(x=x, y=0.0, width=10.0, height=10.0,
                    stroke=Stroke(color=Color.from_hex("#000000"), width=1.0) if said == "rect" else None)
    return Path(d=(MoveTo(x, 0.0), LineTo(x + 50.0, 40.0)), stroke_brush=said,
                stroke=Stroke(color=Color.from_hex("#000000"), width=2.0))


@pytest.mark.parametrize("c", CORPUS["drawn"], ids=lambda c: str(c["selected"]))
def test_which_selections_their_brushes_draw(c):
    kids = tuple(_element(s, 60.0 * i) for i, s in enumerate(c["selected"]))
    # A plain line that is not selected says nothing.
    store = StateStore(document=store_doc(Layer(name="L", children=(*kids, _element(None))),
                                          selected=[[0, i] for i in range(len(kids))]))
    store.set_data_path("brush_libraries", _libs())
    assert store.eval_context()["active_document"]["selection_drawn_by_brushes"] is c["drawn"]


def test_the_stroke_panel_disables_what_a_brush_passes_over():
    """Every field, button and choice but the weight, and the caps and joins of
    the menu (STROKES.md, In which order a stroke is drawn)."""
    panel = BUNDLE["panels"]["stroke_panel_content"]
    seen = {}

    def walk(node):
        if isinstance(node, dict):
            if str(node.get("id", "")).startswith("stk_") and node["type"] != "container":
                seen[node["id"]] = (node.get("bind") or {}).get("disabled")
            node = list(node.values())
        if isinstance(node, list):
            for v in node:
                walk(v)
    walk(panel["content"])

    def off(expr, drawn):
        ctx = {"panel": {"join": "miter", "dashed": True}, "state": {"stroke_brush": "lib/a"},
               "active_document": {"selection_drawn_by_brushes": drawn}}
        return expr is not None and evaluate(expr, ctx).to_bool()
    assert len(seen) == 33 and [i for i, e in seen.items() if not off(e, True)] == ["stk_weight"]
    assert [i for i, e in seen.items() if off(e, False)] == [], "the brush for new strokes disables nothing"
    rows = [m for m in panel["menu"] if isinstance(m, dict) and m["action"] != "close_panel"]
    for row in rows:
        ctx = {"active_document": {"selection_drawn_by_brushes": True}}
        assert evaluate(row["enabled_when"], ctx).to_bool() is False
    assert len(rows) == 6
