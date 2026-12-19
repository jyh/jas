"""An original and its live copies moved together (SYMBOLS.md section 7, Move) in
the reference: by a drag and by Align. Twin of the arms in Rust
``document/together.rs``; the shared cases are in
``operations/move_transform_aware.json`` and ``paste_live_copies.json``."""

from __future__ import annotations

import dataclasses
from pathlib import Path

import pytest

from workspace_interpreter.state_store import _op_layer_on_path

_op_layer_on_path()

from document.controller import Controller
from document.document import ElementSelection, Selection
from document.model import Model
from geometry.svg import svg_to_document

from workspace_interpreter.align_law import apply_align_to_document as apply_align
from workspace_interpreter.effects import _element_evaluated_bbox

EIGHT = Path(__file__).resolve().parents[2] / "test_fixtures" / "svg" / "originals_and_copies.svg"


def _doc(selected):
    doc = svg_to_document(EIGHT.read_text(encoding="utf-8"))
    return dataclasses.replace(doc, selection=Selection.of([ElementSelection.all((0, i)) for i in selected]))


def _boxes(doc):
    held = [None]
    return [_element_evaluated_bbox(doc, (0, i), "geometric_bounds", held) for i in range(len(doc.layers[0].children))]


def test_everything_selected_goes_as_far_as_it_is_dragged():
    before = _boxes(_doc([]))
    assert len(before) == 8
    for which in range(1, 1 << 8):
        chosen = [i for i in range(8) if which >> i & 1]
        model = Model(document=_doc(chosen))
        Controller(model=model).move_selection(12.0, -7.0)
        after = _boxes(model.document)
        for i in chosen:
            went = (after[i][0] - before[i][0], after[i][1] - before[i][1])
            assert went == pytest.approx((12.0, -7.0)), (chosen, i)


def test_a_corner_of_an_original_brings_its_copy_nothing():
    doc = dataclasses.replace(_doc([]), selection=Selection.of(
        [ElementSelection.partial((0, 0), {0}), ElementSelection.all((0, 1))]))
    model = Model(document=doc)
    Controller(model=model).move_selection(12.0, -7.0)
    t = model.document.get_element((0, 1)).transform
    assert (t.e, t.f) == (42.0, -7.0)


@pytest.mark.parametrize("op, edge", [("align_bottom", lambda b: b[1] + b[3]), ("align_right", lambda b: b[0] + b[2])])
def test_align_puts_copies_where_it_puts_originals(op, edge):
    doc = apply_align(_doc([0, 1, 2, 6, 7]), op, {}, [])
    at = _boxes(doc)
    assert [edge(at[i]) for i in (1, 2, 6, 7)] == pytest.approx([edge(at[0])] * 4)
    assert apply_align(doc, op, {}, []) is None, "a second press finds them there"
