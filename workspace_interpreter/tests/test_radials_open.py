"""What the importer keeps of a radial gradient of another program
(``test_fixtures/paint/radials.json``, GRADIENT.md, *Where a radial stands*)
against the Python reference SVG reader. The colours of the same cases are read
by the apps' painters.

Rust reads the same fields in
``jas_dioxus/src/geometry/svg.rs::radials_of_other_programs_open``
and Swift in
``JasSwift/Tests/Geometry/RadialFieldsTests.swift::radialsOfOtherProgramsOpen``.
"""

from __future__ import annotations

import json
import os

from workspace_interpreter.state_store import _op_layer_on_path

_op_layer_on_path()

from geometry.svg import svg_to_document

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
FIXTURE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "paint", "radials.json")


def test_radials_of_other_programs_open():
    with open(FIXTURE_PATH, encoding="utf-8") as f:
        cases = json.load(f)["cases"]
    assert len(cases) >= 15
    wrong = []
    for c in cases:
        doc = svg_to_document(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">{c["svg"]}</svg>')
        elem = doc.layers[0].children[0]
        g = elem.stroke_gradient if c["on"] == "stroke" else elem.fill_gradient
        if g is None:
            wrong.append(f"{c['name']}: no gradient")
            continue
        for key, want in c["fields"].items():
            got = getattr(g, key)
            if (got is None) != (want is None) or abs((got or 0.0) - (want or 0.0)) > 1e-3:
                wrong.append(f"{c['name']}: {key} is {got}, not {want}")
    assert not wrong, "\n".join(wrong)
