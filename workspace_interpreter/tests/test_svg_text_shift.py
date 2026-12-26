"""Item 292: inner dx/dy on a tspan replaces outer dx/dy while keeping dominant-baseline."""
import json
import os
import sys

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(REPO_ROOT, "jas"))

from geometry.svg import svg_to_document
from geometry.test_json import document_to_test_json

TEXT_FIRST_SHIFT_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_css", "text_first_shift.json")


def test_svg_text_first_shift_corpus():
    with open(TEXT_FIRST_SHIFT_PATH, encoding="utf-8") as f:
        cases = json.load(f)["cases"]
    assert len(cases) >= 19
    for c in cases:
        got = document_to_test_json(svg_to_document(c["svg"]))
        want = document_to_test_json(svg_to_document(c["twin"]))
        assert got == want, c["name"]
