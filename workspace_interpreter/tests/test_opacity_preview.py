"""Shared Opacity panel preview corpus tests (Item 33, row 664)."""
import json
import os
import sys

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(REPO_ROOT, "jas"))

from geometry.svg import svg_to_document
from workspace_interpreter.opacity_preview import resolve_opacity_preview

FIXTURE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "opacity_preview", "previews.json")


def test_opacity_preview_corpus():
    with open(FIXTURE_PATH, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) >= 18
    for c in cases:
        doc = svg_to_document(c["svg"])
        got = resolve_opacity_preview(doc, c["selection"], c["key"])
        assert got == c["expect"], f"{c['name']}: got {got}, expected {c['expect']}"
