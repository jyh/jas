"""Cross-language fixture runner for Item 308: move_path_command_points,
closed_path_twins, Polyline move, and move_all_equals_translate_for_every_kind."""
from __future__ import annotations

import json
import os
import sys

import pytest

_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
if os.path.join(_ROOT, "jas") not in sys.path:
    sys.path.insert(0, os.path.join(_ROOT, "jas"))

from document.document import ElementSelection
from document.model import Model
from document.op_apply import op_apply
from geometry.element import (
    ArcTo,
    Circle,
    ClosePath,
    CompoundOperation,
    CompoundShape,
    CurveTo,
    Ellipse,
    GeneratedElem,
    Group,
    Layer,
    Line,
    LineTo,
    MoveTo,
    Path,
    Polygon,
    Polyline,
    QuadTo,
    RecordedElem,
    Rect,
    ReferenceElem,
    SmoothCurveTo,
    SmoothQuadTo,
    Text,
    TextPath,
    Transform,
    TransformedElem,
    move_control_points,
    translate_element,
)
from geometry.test_json import document_to_test_json, test_json_to_document

_FIXTURE = os.path.join(_ROOT, "test_fixtures", "algorithms", "move_path_command_points.json")


def _load_cases():
    with open(_FIXTURE, encoding="utf-8") as f:
        return json.load(f)["cases"]


@pytest.mark.parametrize("case", _load_cases(), ids=lambda c: c["name"])
def test_move_path_command_points_case(case):
    doc = test_json_to_document(json.dumps(case["doc"]))
    model = Model()
    model.set_document_unbracketed(doc)
    model.begin_txn()
    op_apply(model, {"op": "move_selection", "dx": case["dx"], "dy": case["dy"]})
    model.commit_txn()

    want = document_to_test_json(test_json_to_document(json.dumps(case["expected"])))
    got = document_to_test_json(model.document)
    assert got == want, f"{case['name']}:\ngot:  {got}\nwant: {want}"


def test_move_all_equals_translate_for_every_kind():
    """Python twin of Rust `move_all_equals_translate_for_every_kind` and Swift
    `moveAllEqualsTranslateForEveryKind`, covering EVERY Element kind."""
    leaf = Rect(x=3.0, y=4.0, width=10.0, height=10.0)
    line = Line(x1=0.0, y1=0.0, x2=5.0, y2=5.0)
    all8 = (
        MoveTo(0.0, 0.0),
        LineTo(10.0, 0.0),
        CurveTo(15.0, 5.0, 20.0, 5.0, 25.0, 0.0),
        SmoothCurveTo(30.0, -5.0, 35.0, 0.0),
        QuadTo(40.0, 10.0, 45.0, 0.0),
        SmoothQuadTo(55.0, 0.0),
        ArcTo(20.0, 10.0, 0.0, False, True, 70.0, 5.0),
        ClosePath(),
    )
    kinds = [
        ("rect", leaf),
        ("line", line),
        ("circle", Circle(cx=10.0, cy=12.0, r=5.0)),
        ("ellipse", Ellipse(cx=10.0, cy=12.0, rx=8.0, ry=4.0)),
        ("polyline", Polyline(points=((0.0, 0.0), (1.0, 2.0), (4.0, 1.0)))),
        ("polygon", Polygon(points=((0.0, 0.0), (10.0, 0.0), (5.0, 10.0)))),
        ("path", Path(d=all8)),
        ("point_text", Text(x=10.0, y=20.0, content="hi")),
        ("area_text", Text(x=10.0, y=20.0, content="hi", width=50.0, height=30.0)),
        ("text_path", TextPath(d=all8[:-1], content="arc")),
        ("group", Group(children=(leaf, line))),
        ("layer", Layer(children=(leaf,), name="L")),
        ("nested_group", Group(children=(Group(children=(leaf,)),))),
        ("compound_shape", CompoundShape(operation=CompoundOperation.UNION, operands=(leaf, line))),
        ("reference", ReferenceElem(target="a")),
        ("recorded", RecordedElem(inputs=("a",))),
        ("generated", GeneratedElem(concept_id="star")),
        ("transformed", TransformedElem(child=leaf, matrix=Transform.scale(2.0, 2.0))),
    ]
    dx, dy = 10.0, 20.0
    all_kind = ElementSelection.all((0,)).kind
    disagreed = []
    for name, elem in kinds:
        moved = move_control_points(elem, all_kind, dx, dy)
        translated = translate_element(elem, dx, dy)
        if moved != translated:
            stationary = " — it did not move AT ALL" if moved == elem else ""
            disagreed.append(f"{name}: move_control_points(ALL) != translate_element{stationary}")
    assert not disagreed, "moving with ALL must equal translating: " + "; ".join(disagreed)
