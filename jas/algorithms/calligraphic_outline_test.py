"""Tests for calligraphic_outline. Mirrors the JS / Rust unit tests."""

from __future__ import annotations

import math

import pytest

from algorithms.calligraphic_outline import (
    CalligraphicBrush, calligraphic_outline,
)
from geometry.element import MoveTo, LineTo, CurveTo


def test_empty_input_returns_empty():
    brush = CalligraphicBrush(angle=0.0, roundness=100.0, size=4.0)
    assert calligraphic_outline([], brush) == []


def test_single_move_returns_empty():
    brush = CalligraphicBrush(angle=0.0, roundness=100.0, size=4.0)
    assert calligraphic_outline([MoveTo(0.0, 0.0)], brush) == []


def test_horizontal_line_with_circular_brush():
    brush = CalligraphicBrush(angle=0.0, roundness=100.0, size=4.0)
    cmds = [MoveTo(0.0, 0.0), LineTo(10.0, 0.0)]
    pts = calligraphic_outline(cmds, brush)
    for (_, y) in pts:
        assert abs(abs(y) - 2.0) < 1e-3
    xs = [p[0] for p in pts]
    assert min(xs) == pytest.approx(0.0)
    assert max(xs) == pytest.approx(10.0)


def test_brush_angle_parallel_uses_minor_axis():
    brush = CalligraphicBrush(angle=0.0, roundness=50.0, size=4.0)
    cmds = [MoveTo(0.0, 0.0), LineTo(10.0, 0.0)]
    pts = calligraphic_outline(cmds, brush)
    for (_, y) in pts:
        assert abs(abs(y) - 1.0) < 1e-3


def test_brush_angle_perpendicular_uses_major_axis():
    brush = CalligraphicBrush(angle=90.0, roundness=50.0, size=4.0)
    cmds = [MoveTo(0.0, 0.0), LineTo(10.0, 0.0)]
    pts = calligraphic_outline(cmds, brush)
    for (_, y) in pts:
        assert abs(abs(y) - 2.0) < 1e-3


def test_circular_brush_independent_of_path_direction():
    brush = CalligraphicBrush(angle=30.0, roundness=100.0, size=4.0)
    cmds = [MoveTo(0.0, 0.0), LineTo(10.0, 10.0)]
    pts = calligraphic_outline(cmds, brush)
    for (x, y) in pts:
        dist = abs(x - y) / math.sqrt(2.0)
        assert abs(dist - 2.0) < 1e-3


def test_cubic_curve_sampled_and_outlined():
    brush = CalligraphicBrush(angle=0.0, roundness=100.0, size=4.0)
    cmds = [
        MoveTo(0.0, 0.0),
        CurveTo(x1=3.0, y1=5.0, x2=7.0, y2=5.0, x=10.0, y=0.0),
    ]
    pts = calligraphic_outline(cmds, brush)
    assert len(pts) > 50
    ys = [p[1] for p in pts]
    assert max(ys) > 3.0
    assert min(ys) < -0.5


def test_shared_calligraphic_outline_corpus():
    """Shared corpus ``test_fixtures/algorithms/calligraphic_outline.json`` (S-4, 9 vectors)."""
    import json
    import os
    from geometry.element import ClosePath, QuadTo

    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    fixture = os.path.join(root, "test_fixtures", "algorithms", "calligraphic_outline.json")
    with open(fixture, encoding="utf-8") as fh:
        raw = json.load(fh)
    vectors = raw if isinstance(raw, list) else raw["vectors"]
    vectors = [v for v in vectors if not v.get("_skip", False)]

    kinds = {
        "M": lambda c: MoveTo(c["x"], c["y"]),
        "L": lambda c: LineTo(c["x"], c["y"]),
        "C": lambda c: CurveTo(c["x1"], c["y1"], c["x2"], c["y2"], c["x"], c["y"]),
        "Q": lambda c: QuadTo(c["x1"], c["y1"], c["x"], c["y"]),
        "Z": lambda _c: ClosePath(),
    }
    checked = 0
    for tc in vectors:
        fn = tc["function"]
        assert fn == "calligraphic_outline", f"Unknown calligraphic_outline function: {fn}"
        cmds = [kinds[c["cmd"]](c) for c in tc["element"].get("d", [])]
        b = tc["brush"]
        brush = CalligraphicBrush(angle=b["angle"], roundness=b["roundness"], size=b["size"])
        got = calligraphic_outline(cmds, brush)
        want = tc["expected"]
        assert len(got) == len(want), f"{tc['name']}: point count {len(got)} != {len(want)}"
        for (gx, gy), (wx, wy) in zip(got, want, strict=True):
            assert abs(gx - wx) <= 1e-9 and abs(gy - wy) <= 1e-9, (
                f"{tc['name']}: ({gx}, {gy}) != ({wx}, {wy})"
            )
        checked += 1
    assert checked == 9, f"expected 9 vectors, checked {checked}"


def test_calligraphic_outline_s4_edge_paths():
    """S-4 edge paths: M Z, M L Z Z, Z Z, M Z L match Rust/Swift."""
    from geometry.element import ClosePath

    brush = CalligraphicBrush(angle=30.0, roundness=40.0, size=6.0)
    assert calligraphic_outline([MoveTo(5.0, 5.0), ClosePath()], brush) == []
    assert calligraphic_outline([ClosePath(), ClosePath()], brush) == []
    assert calligraphic_outline([MoveTo(5.0, 5.0), ClosePath(), LineTo(15.0, 5.0)], brush) == []
    single_z = calligraphic_outline([MoveTo(5.0, 5.0), LineTo(15.0, 5.0), ClosePath()], brush)
    double_z = calligraphic_outline(
        [MoveTo(5.0, 5.0), LineTo(15.0, 5.0), ClosePath(), ClosePath()], brush
    )
    assert len(single_z) > 0
    assert double_z == single_z
