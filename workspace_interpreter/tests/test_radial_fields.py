"""Where a radial stands and how far a gradient goes
(``test_fixtures/svg_gradients/radial_fields.json``, GRADIENT.md): how the
Python reference reads and writes the canonical gradient.

Rust reads the same file in
``jas_dioxus/src/geometry/test_json.rs::radial_fields_corpus``
and Swift in
``JasSwift/Tests/Geometry/RadialFieldsTests.swift::radialFieldsCorpus``.
"""

from __future__ import annotations

import json
import os

from workspace_interpreter.state_store import _op_layer_on_path

_op_layer_on_path()

from geometry.element import Gradient
from geometry.test_json import gradient_json, parse_gradient

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
FIXTURE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_gradients", "radial_fields.json")
PLAIN = ("angle", "aspect_ratio", "radius", "center_x", "center_y", "focus_x", "focus_y")


def _fields(g: Gradient) -> dict:
    return {**{k: getattr(g, k) for k in PLAIN}, "spread_method": g.spread_method.value}


def test_radial_fields_corpus():
    with open(FIXTURE_PATH, encoding="utf-8") as f:
        data = json.load(f)
    assert len(data["cases"]) == data["count"] == 14
    wrong = []
    for c in data["cases"]:
        g = parse_gradient(c["read"])
        if _fields(g) != c["fields"]:
            wrong.append(f"{c['name']}: read {_fields(g)}")
        if gradient_json(g) != c["written"]:
            wrong.append(f"{c['name']}: wrote {gradient_json(g)}")
        # What is written is read as the same gradient, and not as an old one.
        if parse_gradient(json.loads(c["written"])) != g:
            wrong.append(f"{c['name']}: is another gradient when it is read again")
        if Gradient.from_json(c["read"]) != g or Gradient.from_json(g.to_json()) != g:
            wrong.append(f"{c['name']}: the model's own JSON says otherwise")
    assert not wrong, "\n".join(wrong)


def test_lenient_gradient_json_corpus():
    path = os.path.join(REPO_ROOT, "test_fixtures", "svg_gradients", "lenient_json.json")
    with open(path, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) >= 6
    wrong = []
    for c in cases:
        g = parse_gradient(c["read"])
        got = gradient_json(g)
        if got != c["written"]:
            wrong.append(f"{c['name']}:\n  got ={got}\n  want={c['written']}")
    assert not wrong, "\n".join(wrong)
