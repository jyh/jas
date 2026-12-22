"""What the importer keeps of a gradient of another program that repeats or
reflects (``test_fixtures/paint/spreads.json``, GRADIENT.md, *How it is drawn*)
against the Python reference SVG reader. The colours of the same cases are read
by the apps' painters.
"""

from __future__ import annotations

import json
import os

from workspace_interpreter.state_store import _op_layer_on_path

_op_layer_on_path()

from geometry.svg import svg_to_document

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
FIXTURE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "paint", "spreads.json")


def _rgb(hex_colour):
    return [int(hex_colour[i:i + 2], 16) for i in (1, 3, 5)]


def test_spreads_of_other_programs_open():
    with open(FIXTURE_PATH, encoding="utf-8") as f:
        cases = json.load(f)["cases"]
    assert len(cases) >= 19
    wrong = []
    for c in cases:
        doc = svg_to_document(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">{c["svg"]}</svg>')
        elem = doc.layers[0].children[0]
        g = elem.stroke_gradient if c["on"] == "stroke" else elem.fill_gradient
        if g is None:
            wrong.append(f"{c['name']}: no gradient")
            continue
        want = dict(c["fields"])
        got = [g.type.value, g.spread_method.value]
        if got != [want.pop("type"), want.pop("spread_method")]:
            wrong.append(f"{c['name']}: {got}, not {c['fields']}")
        stops = want.pop("stops")
        if len(stops) != len(g.stops) or any(
                abs(s.location - at) > 1e-3 or max(abs(a - b) for a, b in zip(_rgb(s.color), _rgb(colour))) > 1
                for s, (at, colour) in zip(g.stops, stops)):
            wrong.append(f"{c['name']}: {[(s.location, s.color) for s in g.stops]}, not {stops}")
        for key, value in want.items():
            if abs(getattr(g, key) - value) > 1e-3:
                wrong.append(f"{c['name']}: {key} is {getattr(g, key)}, not {value}")
    assert not wrong, "\n".join(wrong)


def test_a_repeated_gradient_on_a_shape_with_no_size_opens():
    for shape in ('<line x1="5" y1="5" x2="5" y2="5" stroke="url(#g)"/>', '<rect x="5" y="5" width="0" height="0" fill="url(#g)"/>',
                  '<path d="M5,5" stroke="url(#g)"/>'):
        for kind in ('linear', 'radial'):
            doc = svg_to_document(
                '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><defs>'
                f'<{kind}Gradient id="g" gradientUnits="userSpaceOnUse" spreadMethod="repeat"><stop offset="0.2" stop-color="red"/>'
                f'<stop offset="0.8" stop-color="blue"/></{kind}Gradient></defs>{shape}</svg>')
            assert len(doc.layers[0].children) == 1, shape
