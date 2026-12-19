"""Shared SVG stroke-miterlimit corpus (``test_fixtures/svg_miter/miter_limit.json``)
against the Python reference SVG codec.

Rust reads the same fixture in ``jas_dioxus/src/geometry/svg.rs::svg_miter_limit_corpus``
and Swift in ``JasSwift/Tests/Geometry/SvgTests.swift::svgMiterLimitCorpus``.
"""

from __future__ import annotations

import json
import os

from workspace_interpreter.state_store import _op_layer_on_path

_op_layer_on_path()

from geometry.svg import document_to_svg, svg_to_document

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
CORPUS_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_miter", "miter_limit.json")


def test_svg_miter_limit_corpus():
    with open(CORPUS_PATH, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) >= 10
    for case in cases:
        name = case["name"]
        doc = svg_to_document(case["svg"])
        elem = doc.layers[0].children[0]
        assert elem.stroke is not None, f"{name}: missing stroke"
        assert elem.stroke.miter_limit == case["expected_miter_limit"], (
            f"{name}: imported miter_limit={elem.stroke.miter_limit}, "
            f"expected {case['expected_miter_limit']}"
        )
        out = document_to_svg(doc)
        assert case["expected_written_attr"] in out, (
            f"{name}: writer did not emit {case['expected_written_attr']}:\n{out}"
        )
        reopened = svg_to_document(out).layers[0].children[0]
        assert reopened.stroke is not None, f"{name}: missing stroke after round-trip"
        assert reopened.stroke.miter_limit == case["expected_miter_limit"], (
            f"{name}: round-trip miter_limit={reopened.stroke.miter_limit}, "
            f"expected {case['expected_miter_limit']}"
        )
