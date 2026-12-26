"""Equivalence vectors shared with the Rust reference
(jas_dioxus/src/algorithms/pattern_along_path.rs) and the Swift / OCaml
ports: a diamond side tile tiled twice along a straight 100-long path."""

from algorithms.pattern_along_path import PatternBrush, pattern_along_path
from geometry.element import MoveTo, LineTo


def _brush():
    return PatternBrush(
        tile_width=100.0, tile_height=20.0,
        side=[[(0.0, 10.0), (50.0, 0.0), (100.0, 10.0), (50.0, 20.0)]],
        scale=100.0, spacing=0.0, flip_across=False, flip_along=False,
        stroke_weight=10.0,
    )


def _close(a, x, y):
    return abs(a[0] - x) < 1e-6 and abs(a[1] - y) < 1e-6


def test_straight_path_tiles_twice():
    out = pattern_along_path([MoveTo(0.0, 0.0), LineTo(100.0, 0.0)], _brush())
    assert len(out) == 2
    assert _close(out[0][0], 0.0, 0.0)
    assert _close(out[0][1], 25.0, -5.0)
    assert _close(out[0][2], 50.0, 0.0)
    assert _close(out[1][0], 50.0, 0.0)
    assert _close(out[1][2], 100.0, 0.0)


def test_empty_for_degenerate():
    assert pattern_along_path([MoveTo(0.0, 0.0)], _brush()) == []


def test_shared_pattern_along_path_corpus():
    """Shared corpus ``test_fixtures/algorithms/pattern_along_path.json``."""
    import json
    import os
    from geometry.element import ClosePath, CurveTo, QuadTo

    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    fixture = os.path.join(root, "test_fixtures", "algorithms", "pattern_along_path.json")
    with open(fixture, encoding="utf-8") as fh:
        vectors = [v for v in json.load(fh)["vectors"] if not v.get("_skip", False)]

    kinds = {
        "M": lambda c: MoveTo(c["x"], c["y"]),
        "L": lambda c: LineTo(c["x"], c["y"]),
        "C": lambda c: CurveTo(c["x1"], c["y1"], c["x2"], c["y2"], c["x"], c["y"]),
        "Q": lambda c: QuadTo(c["x1"], c["y1"], c["x"], c["y"]),
        "Z": lambda _c: ClosePath(),
    }
    checked = 0
    for tc in vectors:
        cmds = [kinds[c["cmd"]](c) for c in tc["element"].get("d", [])]
        b = tc["brush"]
        brush = PatternBrush(
            tile_width=b.get("tile_width", 0.0),
            tile_height=b.get("tile_height", 0.0),
            side=[[(p[0], p[1]) for p in poly] for poly in b.get("side", [])],
            scale=b.get("scale", 100.0),
            spacing=b.get("spacing", 0.0),
            flip_across=b.get("flip_across", False),
            flip_along=b.get("flip_along", False),
            stroke_weight=b.get("stroke_weight", 1.0),
        )
        got = pattern_along_path(cmds, brush)
        want = tc["expected"]
        assert len(got) == len(want), f"{tc['name']}: poly count {len(got)} != {len(want)}"
        for g_poly, w_poly in zip(got, want):
            assert len(g_poly) == len(w_poly), f"{tc['name']}: vertex count mismatch"
            for (gx, gy), (wx, wy) in zip(g_poly, w_poly):
                assert abs(gx - wx) <= 1e-9 and abs(gy - wy) <= 1e-9, (
                    f"{tc['name']}: ({gx}, {gy}) != ({wx}, {wy})"
                )
        checked += 1
    assert checked >= 7, f"expected >= 7 vectors, checked {checked}"


def test_pattern_along_path_leading_close_draws_same_tiles():
    """S-4: a leading ClosePath is a no-op, so pattern_along_path draws the same tiles."""
    from geometry.element import ClosePath

    with_z = pattern_along_path([ClosePath(), MoveTo(0.0, 0.0), LineTo(100.0, 0.0)], _brush())
    without_z = pattern_along_path([MoveTo(0.0, 0.0), LineTo(100.0, 0.0)], _brush())
    assert len(with_z) == 2
    assert with_z == without_z
