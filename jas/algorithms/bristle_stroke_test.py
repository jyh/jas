"""Equivalence vectors shared with the Rust reference
(jas_dioxus/src/algorithms/bristle_stroke.rs) and the Swift / OCaml ports:
width 4, density 25 -> two bristles at +/-2 along a straight horizontal path."""

from algorithms.bristle_stroke import BristleBrush, bristle_stroke
from geometry.element import MoveTo, LineTo


def _brush():
    return BristleBrush(size=4.0, density=25.0, thickness=30.0, opacity=30.0,
                        stroke_weight=1.0)


def _close(a, x, y):
    return abs(a[0] - x) < 1e-6 and abs(a[1] - y) < 1e-6


def test_straight_path_two_offset_bristles():
    out = bristle_stroke([MoveTo(0.0, 0.0), LineTo(100.0, 0.0)], _brush())
    assert len(out) == 2
    assert _close(out[0][0], 0.0, -2.0)
    assert _close(out[0][1], 100.0, -2.0)
    assert _close(out[1][0], 0.0, 2.0)
    assert _close(out[1][1], 100.0, 2.0)


def test_count_and_alpha():
    b = _brush()
    assert b.count() == 2
    assert abs(b.alpha() - 0.3) < 1e-9


def test_empty_for_degenerate():
    assert bristle_stroke([MoveTo(0.0, 0.0)], _brush()) == []


def test_shared_bristle_stroke_corpus():
    """Shared corpus ``test_fixtures/algorithms/bristle_stroke.json``."""
    import json
    import os
    from geometry.element import ClosePath, CurveTo, QuadTo

    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    fixture = os.path.join(root, "test_fixtures", "algorithms", "bristle_stroke.json")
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
        brush = BristleBrush(
            size=b.get("size", 1.0),
            density=b.get("density", 50.0),
            thickness=b.get("thickness", 50.0),
            opacity=b.get("opacity", 100.0),
            stroke_weight=b.get("stroke_weight", 1.0),
        )
        want = tc["expected"]
        assert set(want.keys()) == {"count", "line_width", "alpha", "bristles"}, (
            f"{tc['name']}: unexpected keys {sorted(want.keys())}"
        )
        assert brush.count() == want["count"], f"{tc['name']}: count mismatch"
        assert abs(brush.line_width() - want["line_width"]) <= 1e-9, f"{tc['name']}: line_width mismatch"
        assert abs(brush.alpha() - want["alpha"]) <= 1e-9, f"{tc['name']}: alpha mismatch"
        got = bristle_stroke(cmds, brush)
        want_bristles = want["bristles"]
        assert len(got) == len(want_bristles), f"{tc['name']}: bristle count mismatch"
        for g_line, w_line in zip(got, want_bristles, strict=True):
            assert len(g_line) == len(w_line), f"{tc['name']}: vertex count mismatch"
            for (gx, gy), (wx, wy) in zip(g_line, w_line, strict=True):
                assert abs(gx - wx) <= 1e-9 and abs(gy - wy) <= 1e-9, (
                    f"{tc['name']}: ({gx}, {gy}) != ({wx}, {wy})"
                )
        checked += 1
    assert checked >= 6, f"expected >= 6 vectors, checked {checked}"


def test_bristle_stroke_leading_close_draws_same_bristles():
    """S-4: a leading ClosePath is a no-op, so bristle_stroke draws the same bristles."""
    from geometry.element import ClosePath

    with_z = bristle_stroke([ClosePath(), MoveTo(0.0, 0.0), LineTo(100.0, 0.0)], _brush())
    without_z = bristle_stroke([MoveTo(0.0, 0.0), LineTo(100.0, 0.0)], _brush())
    assert len(with_z) == 2
    assert with_z == without_z
