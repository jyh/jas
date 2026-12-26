"""Equivalence vectors shared with the Rust reference
(jas_dioxus/src/algorithms/art_along_path.rs) and the Swift / OCaml ports:
a tapered lens (rhombus) warped along a straight horizontal path."""

from algorithms.art_along_path import ArtBrush, art_along_path
from geometry.element import MoveTo, LineTo


def _brush():
    return ArtBrush(
        artwork_width=100.0,
        artwork_height=20.0,
        artwork=[[(0.0, 10.0), (50.0, 0.0), (100.0, 10.0), (50.0, 20.0)]],
        scale=100.0,
        flip_across=False,
        flip_along=False,
        stroke_weight=2.0,
    )


def _close(a, x, y):
    return abs(a[0] - x) < 1e-6 and abs(a[1] - y) < 1e-6


def test_straight_path_warps_to_centered_ribbon():
    out = art_along_path([MoveTo(0.0, 0.0), LineTo(100.0, 0.0)], _brush())
    assert len(out) == 1
    p = out[0]
    assert len(p) == 4
    assert _close(p[0], 0.0, 0.0)
    assert _close(p[1], 50.0, -1.0)
    assert _close(p[2], 100.0, 0.0)
    assert _close(p[3], 50.0, 1.0)


def test_empty_for_degenerate():
    assert art_along_path([MoveTo(0.0, 0.0)], _brush()) == []


def test_flip_across_mirrors_offset():
    b = _brush()
    b.flip_across = True
    out = art_along_path([MoveTo(0.0, 0.0), LineTo(100.0, 0.0)], b)
    assert abs(out[0][1][1] - 1.0) < 1e-6


def test_shared_art_along_path_corpus():
    """Shared corpus ``test_fixtures/algorithms/art_along_path.json``."""
    import json
    import os
    from geometry.element import ClosePath, CurveTo, QuadTo

    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    fixture = os.path.join(root, "test_fixtures", "algorithms", "art_along_path.json")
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
        brush = ArtBrush(
            artwork_width=b.get("artwork_width", 0.0),
            artwork_height=b.get("artwork_height", 0.0),
            artwork=[[(p[0], p[1]) for p in poly] for poly in b.get("artwork", [])],
            scale=b.get("scale", 100.0),
            flip_across=b.get("flip_across", False),
            flip_along=b.get("flip_along", False),
            stroke_weight=b.get("stroke_weight", 1.0),
        )
        got = art_along_path(cmds, brush)
        want = tc["expected"]
        assert len(got) == len(want), f"{tc['name']}: poly count {len(got)} != {len(want)}"
        for g_poly, w_poly in zip(got, want):
            assert len(g_poly) == len(w_poly), f"{tc['name']}: vertex count mismatch"
            for (gx, gy), (wx, wy) in zip(g_poly, w_poly):
                assert abs(gx - wx) <= 1e-9 and abs(gy - wy) <= 1e-9, (
                    f"{tc['name']}: ({gx}, {gy}) != ({wx}, {wy})"
                )
        checked += 1
    assert checked >= 9, f"expected >= 9 vectors, checked {checked}"


def test_shared_art_flatten_corpus():
    """Shared corpus ``test_fixtures/algorithms/art_flatten.json`` (S-4, 9 vectors)."""
    import json
    import os
    from algorithms.art_along_path import _flatten
    from geometry.element import ClosePath, CurveTo, QuadTo

    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    fixture = os.path.join(root, "test_fixtures", "algorithms", "art_flatten.json")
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
        assert fn == "art_flatten", f"Unknown art_flatten function: {fn}"
        cmds = [kinds[c["cmd"]](c) for c in tc["element"].get("d", [])]
        got = _flatten(cmds)
        want = tc["expected"]
        assert len(got) == len(want), f"{tc['name']}: point count {len(got)} != {len(want)} (got={got})"
        for (gx, gy), (wx, wy) in zip(got, want, strict=True):
            assert abs(gx - wx) <= 1e-9 and abs(gy - wy) <= 1e-9, (
                f"{tc['name']}: ({gx}, {gy}) != ({wx}, {wy})"
            )
        checked += 1
    assert checked == 9, f"expected 9 vectors, checked {checked}"


def test_art_along_path_leading_close_draws_same_ribbon():
    """S-4: a leading ClosePath is a no-op, so art_along_path draws the same ribbon."""
    from geometry.element import ClosePath

    with_z = art_along_path([ClosePath(), MoveTo(0.0, 0.0), LineTo(100.0, 0.0)], _brush())
    without_z = art_along_path([MoveTo(0.0, 0.0), LineTo(100.0, 0.0)], _brush())
    assert len(with_z) == 1
    assert with_z == without_z


def test_flatten_s4_edge_paths():
    """S-4 edge paths: M Z, M L Z Z, Z Z, M Z L match Rust/Swift."""
    from algorithms.art_along_path import _flatten
    from geometry.element import ClosePath

    assert _flatten([MoveTo(5.0, 5.0), ClosePath()]) == [(5.0, 5.0)]
    assert _flatten([MoveTo(5.0, 5.0), LineTo(15.0, 5.0), ClosePath(), ClosePath()]) == [
        (5.0, 5.0), (15.0, 5.0), (5.0, 5.0),
    ]
    assert _flatten([ClosePath(), ClosePath()]) == []
    assert _flatten([MoveTo(5.0, 5.0), ClosePath(), LineTo(15.0, 5.0)]) == [(5.0, 5.0)]
