"""The Gradient tool's arithmetic (``workspace_interpreter/gradient_handles.py``,
``transcripts/GRADIENT_TOOL.md``): the shared corpus that Rust and Swift read
too, places worked out on paper, and each drag undone by the handle it moved.
"""

from __future__ import annotations

import json
import math
import random
from pathlib import Path

import pytest

from workspace_interpreter.gradient_handles import anew, drag, handles, hit

CORPUS = json.loads((Path(__file__).resolve().parents[2]
                     / "test_fixtures" / "gradient_tool" / "handles.json").read_text(encoding="utf-8"))


def _ids(section: str) -> list:
    return [pytest.param(c, id=c["name"]) for c in CORPUS[section]]


def _near(got, want) -> bool:
    return got.keys() == want.keys() and all(math.dist(got[k], want[k]) <= 1e-6 for k in want)


@pytest.mark.parametrize("case", _ids("places"))
def test_a_handle_stands_where_the_corpus_says(case):
    assert _near(handles(case["gradient"], tuple(case["box"])), case["expected"])


@pytest.mark.parametrize("case", _ids("drags"))
def test_a_drag_writes_what_the_corpus_says(case):
    before = json.dumps(case["gradient"])
    assert drag(case["gradient"], tuple(case["box"]), case["handle"], tuple(case["press"]),
                tuple(case["pointer"]), case["shift"], CORPUS["near"]) == case["expected"]
    assert json.dumps(case["gradient"]) == before, "the gradient at the press is not written"


@pytest.mark.parametrize("case", _ids("anew"))
def test_a_drag_on_no_handle_writes_what_the_corpus_says(case):
    assert anew(case["gradient"], tuple(case["box"]), tuple(case["press"]),
                tuple(case["pointer"]), case["shift"]) == case["expected"]


@pytest.mark.parametrize("case", _ids("hits"))
def test_a_press_takes_the_handle_the_corpus_says(case):
    places = {k: tuple(v) for k, v in case["places"].items()}
    assert hit(places, tuple(case["pointer"]), case["reach"], case["alt"]) == case["expected"]


def test_places_worked_out_on_paper():
    # A box of 30 by 40 has a diagonal of 50, so its line runs 25 each way.
    at = handles({"type": "linear", "angle": 90}, (0, 0, 30, 40))
    assert _near(at, {"start": (15, 45), "end": (15, -5)})
    # Half the longer side is 20; 150 % of it is 30, and half of that 15.
    # Turned a quarter, the first half-axis points up and the second left.
    at = handles({"type": "radial", "angle": 90, "radius": 150, "aspect_ratio": 50,
                  "center_x": 0.5, "center_y": 0.25}, (0, 0, 30, 40))
    assert _near(at, {"center": (15, 10), "first": (15, -20), "second": (0, 10)})


def test_every_handle_is_in_the_order_that_settles_a_tie():
    seen = {k for c in CORPUS["places"] for k in c["expected"]}
    assert seen == {"start", "end", "center", "first", "second", "focus"}
    assert {c["handle"] for c in CORPUS["drags"]} == seen, "and each is dragged"


def _random_gradient(r: random.Random, kind: str) -> dict:
    g = {"type": kind, "angle": round(r.uniform(-179.9, 180), 1)}
    if kind == "radial":
        g |= {"radius": round(r.uniform(5, 300), 1), "aspect_ratio": round(r.uniform(5, 300), 1),
              "center_x": round(r.uniform(-.2, 1.2), 4), "center_y": round(r.uniform(-.2, 1.2), 4),
              "focus_x": round(r.random(), 4), "focus_y": round(r.random(), 4)}
    return g


def test_a_handle_put_where_another_gradients_stands_makes_it_that_gradient():
    # Each handle writes its own fields: with the others equal, one drag to the
    # other gradient's handle is all it takes. Two directions of one law.
    r = random.Random(7)
    writes = {"start": ["angle"], "end": ["angle"], "center": ["center_x", "center_y"],
              "first": ["radius", "angle"], "second": ["aspect_ratio"], "focus": ["focus_x", "focus_y"]}
    for _ in range(400):
        box = (r.uniform(-50, 50), r.uniform(-50, 50), r.uniform(1, 400), r.uniform(1, 400))
        for kind, names in (("linear", ("start", "end")), ("radial", ("center", "first", "second", "focus"))):
            a, b = _random_gradient(r, kind), _random_gradient(r, kind)
            for name in names:
                want = {**a, **{k: b[k] for k in writes[name]}}
                got = drag(a, box, name, handles(a, box)[name], handles(want, box)[name])
                for k in writes[name]:
                    assert got[k] == pytest.approx(want[k], abs=1e-9), (name, k, a, want)
