"""The reference's reader of ``test_fixtures/algorithms/paste_translate.json``.

The Rust and Swift roundtrip binaries have read this family since it landed; the
reference translates elements too (Align, the op layer), and nothing held it to
the same answers.
"""

from __future__ import annotations

import json
import pathlib

import pytest

from workspace_interpreter.state_store import _op_layer_on_path

_op_layer_on_path()

from document.document import Document
from geometry.element import Layer, translate_element
from geometry.test_json import document_to_test_json, parse_element_json

_VECTORS = json.loads(
    (
        pathlib.Path(__file__).resolve().parents[2]
        / "test_fixtures"
        / "algorithms"
        / "paste_translate.json"
    ).read_text(encoding="utf-8")
)


# The reference's CompoundShape has no ``name`` field, so it drops the one these
# two carry. Strict: the day it keeps it, this list must lose them.
_DROPS_THE_COMPOUND_NAME = {
    "paste_compound_shape_offsets_its_operands",
    "paste_in_place_moves_nothing",
}


@pytest.mark.parametrize(
    "case",
    [
        pytest.param(
            c,
            id=c["name"],
            marks=[pytest.mark.xfail(strict=True, reason="no compound name")]
            if c["name"] in _DROPS_THE_COMPOUND_NAME
            else [],
        )
        for c in _VECTORS
    ],
)
def test_paste_translate(case: dict) -> None:
    moved = translate_element(
        parse_element_json(case["element"]), case["dx"], case["dy"]
    )
    layer = Layer(children=(moved,), name="L0")
    got = document_to_test_json(Document(layers=(layer,), artboards=()))
    assert json.loads(got) == json.loads(case["expected"])
