"""Row 648: a style dimension may be a template in every place it is read, so a
tile's size can follow its menu. ``width`` and ``min_width`` read one since item
38; ``height`` and ``min_height`` took the kind's height without a word.

Rust (`height_template_tests`) and Swift (`HeightTemplateLayoutTests`) assert
these rows one for one.
"""
import pytest

from workspace_interpreter.panel_layout import layout_panel

CTX = {"panel": {"big": True, "h": 32}}
T = "{{if panel.big then 32 else 16}}"


def _h(child: dict, path: list, layout: str = "column") -> int:
    panel = {"content": {"type": "container", "layout": layout, "style": {"alignment": "stretch"}, "children": [child]}}
    return next(r for r in layout_panel(panel, 100, 0, CTX) if r["path"] == path)["rect"]["h"]


def _leaf(**style) -> dict:
    return {"type": "brush_preview", "style": style}


def _box(**style) -> dict:
    return {"type": "container", "style": style, "children": [_leaf(width=10, height=4)]}


@pytest.mark.parametrize("child, path, want", [
    (_leaf(height=T), [0], 32),
    (_leaf(height="{{panel.h / 2}}"), [0], 16),
    (_leaf(height=4, min_height=T), [0], 32),
    (_box(height=T), [0], 32),
    (_box(min_height=T), [0], 32),
    # A template that yields no number is no declaration: the content's height.
    (_box(height="{{panel.none}}"), [0], 4),
], ids=["leaf", "leaf-arithmetic", "leaf-min", "box", "box-min", "no-number"])
def test_a_height_may_be_a_template(child, path, want):
    assert _h(child, path) == want


def test_a_rows_height_template_stretches_its_leaf():
    row = {"type": "container", "layout": "row", "style": {"height": T}, "children": [_leaf(width=10)]}
    assert _h(row, [0, 0]) == 32


def test_a_leaf_with_a_height_template_does_not_stretch():
    row = {"type": "container", "layout": "row", "style": {"height": 60}, "children": [_leaf(width=10, height=T)]}
    assert _h(row, [0, 0]) == 32


def test_a_stretched_leafs_min_height_template_floors_it():
    row = {"type": "container", "layout": "row", "children": [_leaf(width=10, min_height=T), _leaf(width=10, height=20)]}
    assert _h(row, [0, 0]) == 32
    # In a row that says its own height the floor is all that holds the leaf up.
    low = {"type": "container", "layout": "row", "style": {"height": 20}, "children": [_leaf(width=10, min_height=T)]}
    assert _h(low, [0, 0]) == 32
