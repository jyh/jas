"""Shared twin corpus for Item 298: preserve text-decoration paint on `<text>`."""
from __future__ import annotations

import json
import os
import sys

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
JAS_DIR = os.path.join(REPO_ROOT, "jas")
if JAS_DIR not in sys.path:
    sys.path.insert(0, JAS_DIR)

from geometry.svg import svg_to_document  # noqa: E402
from geometry.test_json import document_to_test_json  # noqa: E402

FIXTURE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_css", "text_decoration_hoist.json")


def test_svg_text_decoration_hoist_corpus() -> None:
    data = json.load(open(FIXTURE_PATH, encoding="utf-8"))
    for case in data["cases"]:
        got = document_to_test_json(svg_to_document(case["svg"]))
        want = document_to_test_json(svg_to_document(case["twin_svg"]))
        assert got == want, f"{case['name']}: got != twin"
