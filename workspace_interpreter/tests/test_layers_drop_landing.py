"""Where a row of the Layers panel lands when it is let go over another
(layers.yaml, Drag-and-Drop; the reference's arm).

Replays ``test_fixtures/algorithms/layers_drop_landing.json``: the landing, and
the drawing once ``move_elements`` has run with it. Twins: Rust
``document/layers_drop.rs``, Swift ``Tests/Panels/LayersDropTests.swift``.
"""

from __future__ import annotations

import json
import os
import sys

import pytest

_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
_JAS_DIR = os.path.join(_ROOT, "jas")
if _JAS_DIR not in sys.path:
    sys.path.insert(0, _JAS_DIR)

from document.model import Model
from document.op_apply import drop_landing, op_apply
from geometry.element import Group, Layer
from geometry.svg import svg_to_document

_FIXTURES = os.path.join(_ROOT, "test_fixtures")

with open(os.path.join(_FIXTURES, "algorithms", "layers_drop_landing.json"), encoding="utf-8") as _f:
    _CORPUS = json.load(_f)


def _outline(elements) -> str:
    """The drawing in one line, bottom first: a layer by its name, any other
    element by its id, and what a layer or a group holds in brackets. A scaled
    group is told as one element."""
    def one(e):
        if not isinstance(e, Group):
            return e.id or e.child.id
        return f"{e.name if isinstance(e, Layer) else e.id}({_outline(e.children)})"
    return " ".join(one(e) for e in elements)


def _apply(model, op):
    model.begin_txn()
    op_apply(model, op)
    model.commit_txn()


@pytest.mark.parametrize("case", _CORPUS["cases"], ids=lambda c: c["name"])
def test_layers_drop_landing(case):
    with open(os.path.join(_FIXTURES, "svg", _CORPUS["setup_svg"]), encoding="utf-8") as f:
        model = Model(svg_to_document(f.read()))
    for op in case.get("ops", []):
        _apply(model, op)
    before = _outline(model.document.layers)
    dragged = [tuple(p) for p in case["dragged"]]
    got = drop_landing(model.document, dragged, tuple(case["row"]), case["at"],
                       case.get("filtering", False))
    want = case["want"]
    if want is None:
        assert got is None
        return
    assert {"zone": got.zone, "parent": list(got.parent), "index": got.index, "refused": got.refused} == want
    if want["refused"] == "filter_active":
        return  # the panel's own rule: the operation knows no search
    _apply(model, {"op": "move_elements", "paths": case["dragged"], "parent": want["parent"], "index": want["index"]})
    assert _outline(model.document.layers) == case.get("after", before)


def test_the_corpus_asks_every_zone_and_every_rule():
    wants = [c["want"] for c in _CORPUS["cases"] if c["want"]]
    assert {w["zone"] for w in wants} == {"before", "into", "after"}
    assert {w["refused"] for w in wants} == {
        None, "into_itself_or_descendant", "locked_parent", "wrong_parent_kind", "filter_active"}
