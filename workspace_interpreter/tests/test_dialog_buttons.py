"""Where a dialog's buttons stand, by what every app reads.

Two ways of saying "at the right" were not read by all: a `row` is a grid of
columns, so on the web its bare buttons stood one over the other, and `justify`
is no part of the shared layout, so the Mac and Windows bunched them at the
left. A `spacer` in a `container` with `layout: row` is read by all three.
"""
import json
import os

WORKSPACE = os.path.join(os.path.dirname(__file__), "..", "..", "workspace", "workspace.json")


def _nodes(node):
    if isinstance(node, dict):
        yield node
        for v in node.values():
            yield from _nodes(v)
    elif isinstance(node, list):
        for v in node:
            yield from _nodes(v)


def _dialogs():
    with open(WORKSPACE, encoding="utf-8") as f:
        return json.load(f)["dialogs"]


def _style(node):
    style = node.get("style")
    return style if isinstance(style, dict) else {}


def test_a_row_holds_columns():
    bare = [f"{name}: {c.get('id') or c.get('label') or c.get('type')}"
            for name, d in _dialogs().items() for n in _nodes(d["content"]) if n.get("type") == "row"
            for c in n.get("children", []) if c.get("type") != "col"]
    assert not bare, "\n".join(bare)


def test_what_stands_at_the_right_is_pushed_there_by_a_spacer():
    asked = [f"{name}: {_style(n).get('justify')}"
             for name, d in _dialogs().items() for n in _nodes(d["content"])
             if _style(n).get("justify") in ("end", "between", "space-between", "around")
             and not any(c.get("type") == "spacer" for c in n.get("children", []))]
    assert not asked, "\n".join(asked)


def test_every_dialog_with_buttons_ends_in_a_row_of_them():
    rows = 0
    for name, d in _dialogs().items():
        for n in _nodes(d["content"]):
            kids = n["children"] if isinstance(n.get("children"), list) else []
            labels = [c.get("label") for c in kids if c.get("type") == "button"]
            if "Cancel" in labels and ("OK" in labels or "Save" in labels or len(labels) > 1) and name != "color_picker":
                assert n.get("layout") == "row", name
                rows += 1
    assert rows >= 20, rows


def test_an_indent_is_said_in_the_word_the_apps_read():
    """`padding_left` was written on seven boxes and read by no app, so the
    Eyedropper's parts stood level with the switch they belong to."""
    with open(WORKSPACE, encoding="utf-8") as f:
        workspace = json.load(f)
    words = {k for part in ("dialogs", "panels", "layout") for n in _nodes(workspace.get(part, {}))
             for k in _style(n) if k.startswith("padding")}
    assert words == {"padding"}, sorted(words)
