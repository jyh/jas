"""Shared corpus for Item 282: isolation, broken clip/mask isolation, plus-lighter, tspan blend, nested <svg> clip."""
from __future__ import annotations

import json
import os
import sys

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
JAS_DIR = os.path.join(REPO_ROOT, "jas")
if JAS_DIR not in sys.path:
    sys.path.insert(0, JAS_DIR)

from geometry.svg import document_to_svg, svg_to_document, svg_unread_parts  # noqa: E402

FIXTURE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_css", "isolation_blending.json")


def test_svg_isolation_blending_corpus() -> None:
    data = json.load(open(FIXTURE_PATH, encoding="utf-8"))
    cases = data["cases"]
    assert len(cases) >= 27
    for case in cases:
        name = case["name"]
        svg = case["svg"]
        got_unread = svg_unread_parts(svg)
        assert got_unread == case["expect_unread"], f"{name}: unread {got_unread!r} != {case['expect_unread']!r}"
        saved = document_to_svg(svg_to_document(svg))
        assert svg_unread_parts(saved) == [], f"{name}: reopened saved SVG produced unread {svg_unread_parts(saved)!r}"
        for needle in case["expect_saved_contains"]:
            assert needle in saved, f"{name}: saved missing {needle!r}\n{saved}"
        for needle in case["expect_saved_not_contains"]:
            assert needle not in saved, f"{name}: saved unexpectedly contains {needle!r}\n{saved}"
