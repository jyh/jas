"""The shared corpora of a shape's box and of a path's points, asked of the
reference. CI asks them of the two ports only (``cross_language_algorithms.py
--lang rust,swift``), and the reference had stayed behind both: its box took half
of a stroke on every side whatever its alignment, and its rings lost the piece
drawn right after a close."""

import json
import os

import pytest

from geometry.element import flatten_path_commands
from geometry.live import flatten_path_to_rings
from geometry.test_json import parse_element_json

_CORPORA = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                        "..", "..", "test_fixtures", "algorithms")


def _cases(name):
    with open(os.path.join(_CORPORA, name), encoding="utf-8") as f:
        return [pytest.param(c, id=c["name"]) for c in json.load(f)]


def _flat(value):
    return [n for v in value for n in _flat(v)] if isinstance(value, (list, tuple)) else [value]


def _shape(value):
    return [_shape(v) for v in value] if isinstance(value, (list, tuple)) else 0


def _agree(got, want):
    assert _shape(got) == _shape(want)
    assert _flat(got) == pytest.approx(_flat(want), abs=1e-4)


@pytest.mark.parametrize("case", _cases("element_bounds.json"))
def test_the_box_of_a_shape(case):
    _agree(parse_element_json(case["element"]).bounds(), case["expected"])


@pytest.mark.parametrize("case", _cases("flatten.json"))
def test_the_points_and_the_rings_of_a_path(case):
    d = parse_element_json(case["element"]).d
    ask = {"flatten": flatten_path_commands, "rings": flatten_path_to_rings}
    _agree(ask[case["function"]](d), case["expected"])
