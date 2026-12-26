"""Shared corpus ``test_fixtures/algorithms/gradient_remap.json`` in the reference.

Drives ``geometry.svg._remap_linear_stops`` directly against the same 13
hand-derived vectors Rust (``gradient_remap::remap_linear_stops``) and Swift
(``remapLinearStops``) run in ``scripts/cross_language_algorithms.py``.
"""

import json
import os

from geometry.element import GradientStop
from geometry.svg import _remap_linear_stops


def test_shared_gradient_remap_corpus():
    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    fixture = os.path.join(root, "test_fixtures", "algorithms", "gradient_remap.json")
    with open(fixture, encoding="utf-8") as fh:
        vectors = [v for v in json.load(fh)["vectors"] if not v.get("_skip", False)]

    checked = 0
    for tc in vectors:
        stops = [
            GradientStop(
                color="#" + s["hex"].lstrip("#"),
                location=s.get("location", 0.0),
                opacity=s.get("opacity", 100.0),
                midpoint_to_next=s.get("midpoint", 50.0),
            )
            for s in tc["stops"]
        ]
        out = _remap_linear_stops(
            stops,
            tc.get("angle", 0.0),
            tuple(tc["parent"]),
            tuple(tc["fragment"]),
        )
        got = [
            {
                "hex": s.color.lstrip("#").lower(),
                "opacity": s.opacity,
                "location": s.location,
                "midpoint": s.midpoint_to_next,
            }
            for s in out
        ]
        assert got == tc["expected"], f"{tc['name']}: got {got!r}, expected {tc['expected']!r}"
        checked += 1
    assert checked >= 13, f"expected >= 13 vectors, checked {checked}"
