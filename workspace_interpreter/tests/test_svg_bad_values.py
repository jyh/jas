"""Shared Item 287 corpus: bad CSS values, color-mix oklab default, rx/ry attr 0, pathLength trailing comma."""
import json
import os
import sys

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(REPO_ROOT, "jas"))
sys.path.insert(0, REPO_ROOT)

from geometry.svg import svg_to_document
from geometry.test_json import document_to_test_json


def test_svg_bad_values_corpus():
    p = os.path.join(REPO_ROOT, "test_fixtures", "svg_css", "bad_values.json")
    with open(p, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) >= 20
    for c in cases:
        got = document_to_test_json(svg_to_document(c["svg"]))
        want = document_to_test_json(svg_to_document(c["twin"]))
        assert got == want, f"{c['name']}:\nGOT:\n{got}\nWANT:\n{want}"
