"""Item 278: nested <svg>/<symbol>/<use> corpus (test_fixtures/svg_css/nested_drawing.json)."""
import json
import os
import sys

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(REPO_ROOT, "jas"))

from geometry.svg import svg_to_document
from geometry.test_json import document_to_test_json

NESTED_DRAWING_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_css", "nested_drawing.json")


def test_svg_nested_drawing_corpus():
    with open(NESTED_DRAWING_PATH, encoding="utf-8") as f:
        cases = json.load(f)["cases"]
    assert len(cases) >= 18
    for c in cases:
        got = document_to_test_json(svg_to_document(c["svg"]))
        want = document_to_test_json(svg_to_document(c["twin"]))
        assert got == want, c["name"]
