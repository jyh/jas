"""Shared standard SVG linear/radial gradient import corpus
(``test_fixtures/svg_gradients/linear_gradients.json``, row 606) against the
Python reference SVG reader.

Rust reads the same file in
``jas_dioxus/src/geometry/svg.rs::svg_linear_gradients_corpus``
and Swift in
``JasSwift/Tests/Geometry/SvgTests.swift::svgLinearGradientsCorpus``.
"""

from __future__ import annotations

import json
import os

from workspace_interpreter.state_store import _op_layer_on_path

_op_layer_on_path()

from geometry.element import GradientType, Rect
from geometry.svg import svg_to_document
from geometry.test_json import document_to_test_json

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
FIXTURE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_gradients", "linear_gradients.json")
STOP_OFFSETS_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_gradients", "stop_offsets_and_cut_color.json")


def _angle_diff_deg(a: float, b: float) -> float:
    d = (a - b + 180.0) % 360.0 - 180.0
    return abs(d)


def _hex_to_rgb255(h: str) -> list[int]:
    h = h.lstrip("#")
    return [int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16)]


def test_svg_linear_gradients_corpus():
    with open(FIXTURE_PATH, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) >= 14

    for c in cases:
        name = c["name"]
        doc = svg_to_document(c["svg"])
        elem = doc.layers[0].children[0]
        assert isinstance(elem, Rect), f"{name}: expected Rect, got {type(elem).__name__}"
        grad = elem.fill_gradient
        assert grad is not None, f"{name}: fill_gradient missing"
        if c["expected_type"] == "linear":
            assert grad.type == GradientType.LINEAR, f"{name}: expected linear, got {grad.type}"
            assert _angle_diff_deg(grad.angle, c["expected_angle"]) < 1e-2, (
                f"{name}: angle={grad.angle:.4f}, expected {c['expected_angle']:.4f}"
            )
            want_stops = c["expected_stops"]
            assert len(grad.stops) == len(want_stops), (
                f"{name}: stop count {len(grad.stops)} != {len(want_stops)}"
            )
            for idx, (got, want) in enumerate(zip(grad.stops, want_stops)):
                assert abs(got.location - want["location"]) < 1e-2, (
                    f"{name}[{idx}]: location={got.location:.4f}, expected {want['location']:.4f}"
                )
                got_rgb = _hex_to_rgb255(got.color)
                for ch, (gv, wv) in enumerate(zip(got_rgb, want["rgb"])):
                    assert abs(gv - wv) <= 1, (
                        f"{name}[{idx}]: rgb={got_rgb}, expected {want['rgb']}"
                    )
        else:
            assert grad.type == GradientType.RADIAL, f"{name}: expected radial, got {grad.type}"
            assert grad.aspect_ratio == 100.0, f"{name}: a circle"
            assert abs(grad.radius - c["expected_radius"]) < 1e-1, (
                f"{name}: radius={grad.radius:.4f}, expected {c['expected_radius']:.4f}"
            )


def test_svg_stop_offsets_and_cut_color_corpus():
    with open(STOP_OFFSETS_PATH, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) >= 7

    wrong = []
    for c in cases:
        name = c["name"]
        got = document_to_test_json(svg_to_document(c["svg"]))
        want = document_to_test_json(svg_to_document(c["twin"]))
        if got != want:
            wrong.append(f"{name}: differs from twin\n  got ={got}\n  want={want}")
    assert not wrong, f"{len(wrong)}/{len(cases)} cases failed:\n" + "\n".join(wrong)
