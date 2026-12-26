"""Polyline simplification tests.

Mirrors the ``#[cfg(test)]`` module in
``jas_dioxus/src/algorithms/simplify.rs`` for cross-language behavioral
equivalence.
"""

from __future__ import annotations

import math

from algorithms.simplify import (
    DEFAULT_CORNER_ANGLE,
    detect_corners,
    simplify_polyline,
)
from geometry.element import ClosePath, CurveTo, LineTo, MoveTo


def test_empty_input_returns_empty():
    assert simplify_polyline([], 0.5, True) == []


def test_two_points_emits_lineto():
    out = simplify_polyline([(0.0, 0.0), (10.0, 0.0)], 0.5, False)
    assert len(out) == 2
    assert isinstance(out[0], MoveTo)
    assert isinstance(out[1], LineTo)


def test_detect_corners_on_square():
    # Closed unit square -- every vertex is a 90 degree corner.
    sq = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]
    corners = detect_corners(sq, DEFAULT_CORNER_ANGLE, True)
    assert corners == [0, 1, 2, 3]


def test_detect_corners_on_collinear_points():
    # Collinear points should not yield corners.
    line = [(float(i), 0.0) for i in range(10)]
    corners = detect_corners(line, DEFAULT_CORNER_ANGLE, False)
    assert corners == [], f"got unexpected corners on a straight line: {corners}"


def test_detect_corners_below_threshold_is_smooth():
    # 25-degree turn -- below the 30-degree threshold, no corner.
    angle = math.radians(25.0)
    pts = [
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0 + 10.0 * math.cos(angle), 10.0 * math.sin(angle)),
    ]
    corners = detect_corners(pts, DEFAULT_CORNER_ANGLE, False)
    assert corners == [], f"25 degree turn should not be a corner, got {corners}"


def test_detect_corners_above_threshold_is_corner():
    # 45-degree turn -- above the 30-degree threshold, marked.
    angle = math.radians(45.0)
    pts = [
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0 + 10.0 * math.cos(angle), 10.0 * math.sin(angle)),
    ]
    corners = detect_corners(pts, DEFAULT_CORNER_ANGLE, False)
    assert corners == [1]


def test_simplify_square_keeps_lines():
    # Closed square -- every edge is straight, so the output should be
    # 4 LineTo + ClosePath after the initial MoveTo. No CurveTo.
    sq = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]
    out = simplify_polyline(sq, 0.5, True)
    curve_count = sum(1 for c in out if isinstance(c, CurveTo))
    line_count = sum(1 for c in out if isinstance(c, LineTo))
    assert curve_count == 0, "square should fit with no curves"
    assert line_count == 4, "square should fit as 4 LineTo segments"
    assert isinstance(out[-1], ClosePath)


def test_simplify_circle_recovers_curves():
    # 32-segment regular circle sampling -- should fit as curves with no
    # corners and no LineTo.
    n = 32
    r = 50.0
    pts = [
        (r * math.cos(2.0 * math.pi * i / n), r * math.sin(2.0 * math.pi * i / n))
        for i in range(n)
    ]
    out = simplify_polyline(pts, 0.5, True)
    curve_count = sum(1 for c in out if isinstance(c, CurveTo))
    line_count = sum(1 for c in out if isinstance(c, LineTo))
    assert curve_count > 0, "circle sampling should fit at least one CurveTo"
    assert line_count == 0, "circle sampling should not produce LineTo"
    assert isinstance(out[-1], ClosePath)


def test_open_polyline_endpoints_are_not_corners():
    # Three collinear points -- endpoints at index 0 and 2 must not be
    # reported as corners, only vertex 1 could (and it shouldn't here
    # because it is collinear).
    pts = [(0.0, 0.0), (5.0, 0.0), (10.0, 0.0)]
    corners = detect_corners(pts, DEFAULT_CORNER_ANGLE, False)
    assert corners == [], f"got {corners}"


def test_shared_simplify_corpus():
    """Shared corpus ``test_fixtures/algorithms/simplify.json``."""
    import json
    import os
    from geometry.element import QuadTo
    from algorithms.simplify import simplify_polyline_with_angle

    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    fixture = os.path.join(root, "test_fixtures", "algorithms", "simplify.json")
    with open(fixture, encoding="utf-8") as fh:
        vectors = [v for v in json.load(fh)["vectors"] if not v.get("_skip", False)]

    def _cmd_to_json(c):
        if isinstance(c, MoveTo):
            return {"cmd": "M", "x": c.x, "y": c.y}
        if isinstance(c, LineTo):
            return {"cmd": "L", "x": c.x, "y": c.y}
        if isinstance(c, CurveTo):
            return {"cmd": "C", "x1": c.x1, "y1": c.y1, "x2": c.x2, "y2": c.y2, "x": c.x, "y": c.y}
        if isinstance(c, QuadTo):
            return {"cmd": "Q", "x1": c.x1, "y1": c.y1, "x": c.x, "y": c.y}
        if isinstance(c, ClosePath):
            return {"cmd": "Z"}
        raise AssertionError(f"unexpected command: {c!r}")

    checked_goldens = 0
    ran_total = 0
    for tc in vectors:
        pts = [(p[0], p[1]) for p in tc["points"]]
        precision = tc.get("precision", 1.0)
        closed = tc.get("closed", False)
        if tc.get("corner_angle") is not None:
            out = simplify_polyline_with_angle(pts, precision, closed, tc["corner_angle"])
        else:
            out = simplify_polyline(pts, precision, closed)
        got = [_cmd_to_json(c) for c in out]
        ran_total += 1
        if "expected" not in tc:
            # Comparison-only vectors without hand-derived goldens still run
            # and must emit well-formed commands.
            assert len(got) > 0, f"{tc['name']}: unexpectedly empty output"
            continue
        want = tc["expected"]
        assert len(got) == len(want), f"{tc['name']}: cmd count {len(got)} != {len(want)}"
        for gc, wc in zip(got, want, strict=True):
            assert set(gc.keys()) == set(wc.keys()), (
                f"{tc['name']}: cmd keys {sorted(gc.keys())} != {sorted(wc.keys())}"
            )
            assert gc["cmd"] == wc["cmd"], f"{tc['name']}: {gc} != {wc}"
            for k in wc:
                if k == "cmd":
                    continue
                assert abs(gc[k] - wc[k]) <= 1e-9, f"{tc['name']}: {k} {gc[k]} != {wc[k]}"
        checked_goldens += 1
    assert checked_goldens >= 7 and ran_total >= 11, (
        f"expected >= 7 goldens / >= 11 total, got {checked_goldens}/{ran_total}"
    )
