"""Item 295: per-run dominant-baseline at own font-size and additive nested baseline-shift."""
import json
import os
import sys

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(REPO_ROOT, "jas"))

from geometry.svg import svg_to_document
from geometry.test_json import document_to_test_json

TEXT_BASELINES_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_css", "text_baselines_add.json")


def test_svg_text_baselines_add_corpus():
    with open(TEXT_BASELINES_PATH, encoding="utf-8") as f:
        cases = json.load(f)["cases"]
    assert len(cases) >= 18
    for c in cases:
        got = document_to_test_json(svg_to_document(c["svg"]))
        want = document_to_test_json(svg_to_document(c["twin"]))
        assert got == want, c["name"]
