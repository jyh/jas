"""Phase 4a of the Python YAML tool-runtime migration. Covers
path_ops.py + regular_shapes.py — the shared geometry kernels."""

from __future__ import annotations

import math
import os
import sys

_JAS_DIR = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
if _JAS_DIR not in sys.path:
    sys.path.insert(0, _JAS_DIR)
_REPO_ROOT = os.path.abspath(os.path.join(_JAS_DIR, ".."))
if _REPO_ROOT not in sys.path:
    sys.path.insert(0, _REPO_ROOT)

from geometry import path_ops, regular_shapes
from geometry.element import ArcTo, ClosePath, CurveTo, LineTo, MoveTo, QuadTo


def _close(a, b, tol=1e-9):
    return abs(a - b) < tol


# ── A path as it is opened ───────────────────────────────


class TestPlainSegments:
    def test_every_path_of_the_shared_pair(self):
        # The SVG reader's own words for the same paths (Chrome draws the two
        # files alike; the app readers are held to the same pair).
        import re
        from geometry.svg import _parse_path_d
        here = os.path.join(_REPO_ROOT, "test_fixtures", "svg")
        paths = [re.findall(r' d="([^"]*)"', open(os.path.join(here, f), encoding="utf-8").read())
                 for f in ("foreign_curves.svg", "foreign_curves_plain.svg")]
        assert len(paths[0]) == len(paths[1]) >= 36
        for foreign, plain in zip(*paths):
            got, want = _parse_path_d(foreign), _parse_path_d(plain)
            assert [type(c) for c in got] == [type(c) for c in want], foreign
            assert {type(c) for c in got} <= {MoveTo, LineTo, CurveTo, QuadTo, ClosePath}
            for a, b in zip(got, want):
                assert all(_close(x, y, 1e-6) for x, y in zip(vars(a).values(), vars(b).values())), foreign

    def test_a_number_that_is_nobodys_stops_the_path(self):
        from geometry.svg import _parse_path_d
        # Leading stray number fails before M; stray numbers after Z stop at the fault.
        assert _parse_path_d("5 M0 0L9 0Z 7 8") == ()
        assert _parse_path_d("M0 0L9 0Z 7 8 L3 3") == (MoveTo(0, 0), LineTo(6.75, 0), ClosePath())

    def test_an_arc_keeps_to_its_ellipse(self):
        for large in (False, True):
            for sweep in (False, True):
                d = path_ops.plain_segments((MoveTo(5, 7), ArcTo(40, 25, 33, large, sweep, 41, 19)))
                c, s = math.cos(math.radians(33)), math.sin(math.radians(33))
                # The centre is the one point as far, by the ellipse's measure,
                # from both ends and from the end of each piece.
                at, unit = (5, 7), lambda p: ((c * p[0] + s * p[1]) / 40, (c * p[1] - s * p[0]) / 25)
                points = [unit(at)]
                for curve in d[1:]:
                    points += [unit(path_ops.eval_cubic(*at, curve.x1, curve.y1, curve.x2, curve.y2,
                                                        curve.x, curve.y, i / 8)) for i in range(1, 9)]
                    at = (curve.x, curve.y)
                assert at == (41, 19)
                (ax, ay), (bx, by) = points[0], points[-1]
                h = math.hypot(bx - ax, by - ay) / 2
                off = math.sqrt(1 - h * h) / h * (1 if large != sweep else -1) / 2
                centre = ((ax + bx) / 2 - off * (by - ay), (ay + by) / 2 + off * (bx - ax))
                for p in points:
                    assert _close(math.hypot(p[0] - centre[0], p[1] - centre[1]), 1, 3e-4), (large, sweep, p)
                # The long way round is more than half of it.
                assert (len(d) - 1 > 2) == large

    def test_sizes_past_what_a_number_holds_are_a_line(self):
        for r in (1e200, 1e308, float("inf")):
            for large in (False, True):
                arc = ArcTo(r, r, 0, large, True, 10, 0)
                assert path_ops.plain_segments((MoveTo(0, 0), arc)) == (MoveTo(0, 0), LineTo(10, 0)), (r, large)
        # One size that a number holds, and a curve that it does not.
        tall = ArcTo(8, 1.7e308, 0, True, True, 10, 0)
        assert path_ops.plain_segments((MoveTo(0, 0), tall)) == (MoveTo(0, 0), LineTo(10, 0))


# ── Basic helpers ────────────────────────────────────────


class TestBasic:
    def test_lerp_midpoint(self):
        assert path_ops.lerp(0.0, 10.0, 0.5) == 5.0
        assert path_ops.lerp(4.0, 8.0, 0.0) == 4.0
        assert path_ops.lerp(4.0, 8.0, 1.0) == 8.0

    def test_eval_cubic_endpoints(self):
        sx, sy = path_ops.eval_cubic(0, 0, 10, 0, 20, 0, 30, 0, 0)
        assert sx == 0.0 and sy == 0.0
        ex, ey = path_ops.eval_cubic(0, 0, 10, 0, 20, 0, 30, 0, 1)
        assert ex == 30.0 and ey == 0.0


# ── Endpoint / start-point ───────────────────────────────


class TestEndpoint:
    def test_cmd_endpoint_variants(self):
        assert path_ops.cmd_endpoint(MoveTo(1, 2)) == (1, 2)
        assert path_ops.cmd_endpoint(LineTo(3, 4)) == (3, 4)
        assert path_ops.cmd_endpoint(
            CurveTo(x1=0, y1=0, x2=0, y2=0, x=5, y=6)
        ) == (5, 6)

    def test_cmd_start_points_chain(self):
        cmds = [MoveTo(1, 1), LineTo(5, 1), LineTo(5, 5)]
        starts = path_ops.cmd_start_points(cmds)
        assert starts == [(0.0, 0.0), (1, 1), (5, 1)]


# ── Flattening ───────────────────────────────────────────


class TestFlatten:
    def test_flatten_line_segments(self):
        cmds = [MoveTo(0, 0), LineTo(10, 0), LineTo(10, 10)]
        pts, cmap = path_ops.flatten_with_cmd_map(cmds)
        assert len(pts) == 3
        assert cmap == [0, 1, 2]

    def test_flatten_curve_20_samples(self):
        cmds = [MoveTo(0, 0),
                CurveTo(x1=0, y1=10, x2=10, y2=10, x=10, y=0)]
        pts, cmap = path_ops.flatten_with_cmd_map(cmds)
        assert len(pts) == 21
        assert cmap.count(1) == 20


# ── Projection ───────────────────────────────────────────


class TestProjection:
    def test_closest_on_line_midpoint(self):
        d, t = path_ops.closest_on_line(0, 0, 10, 0, 5, 5)
        assert _close(d, 5.0)
        assert _close(t, 0.5)

    def test_closest_on_line_clamped(self):
        d, t = path_ops.closest_on_line(0, 0, 10, 0, -5, 0)
        assert _close(d, 5.0)
        assert t == 0.0

    def test_closest_segment_and_t_picks_correct(self):
        cmds = [MoveTo(0, 0), LineTo(10, 0), LineTo(10, 10)]
        r = path_ops.closest_segment_and_t(cmds, 10, 5)
        assert r is not None
        seg, t = r
        assert seg == 2
        assert _close(t, 0.5)


# ── Splitting ────────────────────────────────────────────


class TestSplit:
    def test_split_cubic_midpoint(self):
        first, second = path_ops.split_cubic(0, 0, 0, 10, 10, 10, 10, 0, 0.5)
        assert second[4] == 10 and second[5] == 0
        assert _close(first[4], 5.0)
        assert _close(first[5], 7.5)

    def test_split_cubic_cmd_at(self):
        a, b = path_ops.split_cubic_cmd_at((0, 0), 0, 10, 10, 10, 10, 0, 0.5)
        assert isinstance(a, CurveTo) and _close(a.x, 5.0) and _close(a.y, 7.5)
        assert isinstance(b, CurveTo) and b.x == 10 and b.y == 0


# ── Anchor deletion ──────────────────────────────────────


class TestDelete:
    def test_delete_interior_merges(self):
        cmds = [MoveTo(0, 0), LineTo(10, 0),
                LineTo(20, 0), LineTo(30, 0)]
        r = path_ops.delete_anchor_from_path(cmds, 1)
        assert r is not None
        assert len(r) == 3
        assert isinstance(r[1], LineTo) and r[1].x == 20

    def test_delete_first_promotes_second(self):
        cmds = [MoveTo(0, 0), LineTo(10, 0), LineTo(20, 0)]
        r = path_ops.delete_anchor_from_path(cmds, 0)
        assert r is not None
        assert isinstance(r[0], MoveTo) and r[0].x == 10

    def test_delete_two_anchor_returns_none(self):
        cmds = [MoveTo(0, 0), LineTo(10, 0)]
        assert path_ops.delete_anchor_from_path(cmds, 0) is None


# ── Anchor insertion ─────────────────────────────────────


class TestInsert:
    def test_insert_line_half(self):
        cmds = [MoveTo(0, 0), LineTo(10, 0)]
        r = path_ops.insert_point_in_path(cmds, 1, 0.5)
        assert len(r.commands) == 3
        assert r.anchor_x == 5 and r.anchor_y == 0
        assert r.first_new_idx == 1

    def test_insert_curve_split(self):
        cmds = [MoveTo(0, 0),
                CurveTo(x1=0, y1=10, x2=10, y2=10, x=10, y=0)]
        r = path_ops.insert_point_in_path(cmds, 1, 0.5)
        assert len(r.commands) == 3
        assert all(isinstance(r.commands[i], CurveTo) for i in (1, 2))
        assert _close(r.anchor_x, 5.0)
        assert _close(r.anchor_y, 7.5)


# ── Liang-Barsky ─────────────────────────────────────────


class TestLiangBarsky:
    def test_line_intersects_rect(self):
        assert path_ops.line_segment_intersects_rect(-1, 5, 20, 5, 0, 0, 10, 10)
        assert not path_ops.line_segment_intersects_rect(
            -5, -5, -1, -1, 0, 0, 10, 10)
        assert path_ops.line_segment_intersects_rect(5, 5, 20, 20, 0, 0, 10, 10)

    def test_entry_exit_parameters(self):
        t_min = path_ops.liang_barsky_t_min(-5, 5, 15, 5, 0, 0, 10, 10)
        t_max = path_ops.liang_barsky_t_max(-5, 5, 15, 5, 0, 0, 10, 10)
        assert _close(t_min, 0.25)
        assert _close(t_max, 0.75)


# ── Regular shapes ───────────────────────────────────────


class TestRegularShapes:
    def test_regular_polygon_triangle(self):
        pts = regular_shapes.regular_polygon_points(0, 0, 10, 0, 3)
        assert len(pts) == 3
        p2y = pts[2][1]
        assert _close(pts[0][0], 0) and _close(pts[0][1], 0)
        assert _close(pts[1][0], 10) and _close(pts[1][1], 0)
        assert abs(p2y - (10 * math.sqrt(3) / 2)) < 1e-6

    def test_regular_polygon_degenerate(self):
        pts = regular_shapes.regular_polygon_points(3, 4, 3, 4, 5)
        assert len(pts) == 5
        assert all((x, y) == (3, 4) for x, y in pts)

    def test_star_first_outer_at_top(self):
        pts = regular_shapes.star_points(0, 0, 100, 100, 5)
        assert len(pts) == 10
        assert _close(pts[0][0], 50.0)
        assert _close(pts[0][1], 0.0)

    def test_star_inner_ratio(self):
        assert regular_shapes.STAR_INNER_RATIO == 0.4


# Path to PolygonSet adapters — Blob Brush Phase 1.1.


class TestPolygonSetAdapters:
    def test_path_to_polygon_set_single_square(self):
        cmds = [
            MoveTo(0, 0),
            LineTo(10, 0),
            LineTo(10, 10),
            LineTo(0, 10),
            ClosePath(),
        ]
        ps = path_ops.path_to_polygon_set(cmds)
        assert len(ps) == 1
        assert len(ps[0]) == 4
        assert ps[0][0] == (0, 0)
        assert ps[0][2] == (10, 10)

    def test_path_to_polygon_set_multiple_subpaths(self):
        cmds = [
            MoveTo(0, 0), LineTo(10, 0), LineTo(5, 10), ClosePath(),
            MoveTo(20, 0), LineTo(30, 0), LineTo(25, 10), ClosePath(),
        ]
        ps = path_ops.path_to_polygon_set(cmds)
        assert len(ps) == 2
        assert len(ps[0]) == 3
        assert len(ps[1]) == 3
        assert ps[0][0] == (0, 0)
        assert ps[1][0] == (20, 0)

    def test_polygon_set_to_path_single_ring(self):
        ps = [[(0, 0), (10, 0), (10, 10), (0, 10)]]
        cmds = path_ops.polygon_set_to_path(ps)
        # 4-vertex ring -> MoveTo + 3 LineTo + ClosePath = 5 commands.
        assert len(cmds) == 5
        assert isinstance(cmds[0], MoveTo)
        assert cmds[0].x == 0 and cmds[0].y == 0
        assert isinstance(cmds[4], ClosePath)

    def test_polygon_set_to_path_drops_degenerate_rings(self):
        ps = [
            [(0, 0), (10, 0), (5, 10)],
            [(20, 0), (30, 0)],
        ]
        cmds = path_ops.polygon_set_to_path(ps)
        # Only the valid ring emits commands: MoveTo + 2 LineTo + Close.
        assert len(cmds) == 4

    def test_polygon_set_roundtrip_through_path(self):
        cmds = [
            MoveTo(0, 0),
            LineTo(10, 0),
            LineTo(10, 10),
            LineTo(0, 10),
            ClosePath(),
        ]
        ps1 = path_ops.path_to_polygon_set(cmds)
        cmds2 = path_ops.polygon_set_to_path(ps1)
        ps2 = path_ops.path_to_polygon_set(cmds2)
        assert ps1 == ps2


def _cmd_from_json(c: dict):
    op = c["op"]
    if op == "M":
        return MoveTo(c["x"], c["y"])
    if op == "L":
        return LineTo(c["x"], c["y"])
    if op == "C":
        return CurveTo(x1=c["x1"], y1=c["y1"], x2=c["x2"], y2=c["y2"], x=c["x"], y=c["y"])
    if op == "Q":
        return QuadTo(x1=c["x1"], y1=c["y1"], x=c["x"], y=c["y"])
    if op == "Z":
        return ClosePath()
    raise AssertionError(f"unexpected op {op!r}")


def _assert_cmds_close(got, want, label: str, tol: float = 1e-6):
    assert len(got) == len(want), f"{label}: len {len(got)} != {len(want)} ({got!r})"
    for idx, (g, w) in enumerate(zip(got, want)):
        assert type(g) is type(w), f"{label}[{idx}]: {type(g).__name__} != {type(w).__name__}"
        if isinstance(g, (MoveTo, LineTo)):
            assert abs(g.x - w.x) < tol and abs(g.y - w.y) < tol, f"{label}[{idx}]: {g} != {w}"
        elif isinstance(g, QuadTo):
            assert (
                abs(g.x1 - w.x1) < tol and abs(g.y1 - w.y1) < tol
                and abs(g.x - w.x) < tol and abs(g.y - w.y) < tol
            ), f"{label}[{idx}]: {g} != {w}"
        elif isinstance(g, CurveTo):
            assert (
                abs(g.x1 - w.x1) < tol and abs(g.y1 - w.y1) < tol
                and abs(g.x2 - w.x2) < tol and abs(g.y2 - w.y2) < tol
                and abs(g.x - w.x) < tol and abs(g.y - w.y) < tol
            ), f"{label}[{idx}]: {g} != {w}"


def test_path_anchor_ops_corpus():
    import json
    path = os.path.join(_REPO_ROOT, "test_fixtures", "algorithms", "path_anchor_ops.json")
    with open(path, encoding="utf-8") as f:
        data = json.load(f)

    for case in data["delete_cases"]:
        name = case["name"]
        cmds = [_cmd_from_json(c) for c in case["commands"]]
        got = path_ops.delete_anchor_from_path(cmds, case["anchor_idx"])
        if case["expect"] is None:
            assert got is None, f"{name}: expected None, got {got!r}"
        else:
            assert got is not None, f"{name}: unexpectedly returned None"
            want = [_cmd_from_json(c) for c in case["expect"]]
            _assert_cmds_close(got, want, name)

    for case in data["closest_and_insert_cases"]:
        name = case["name"]
        cmds = [_cmd_from_json(c) for c in case["commands"]]
        px, py = case["click"]
        hit = path_ops.closest_segment_and_t(cmds, px, py)
        assert hit is not None, f"{name}: closest_segment_and_t returned None"
        seg_idx, t = hit
        assert seg_idx == case["expect_seg_idx"], f"{name}: seg_idx={seg_idx}, expected {case['expect_seg_idx']}"
        assert abs(t - case["expect_t"]) < 1e-4, f"{name}: t={t}, expected {case['expect_t']}"
        ins = path_ops.insert_point_in_path(cmds, seg_idx, t)
        assert ins.first_new_idx == case["expect_first_new_idx"], (
            f"{name}: first_new_idx={ins.first_new_idx}, expected {case['expect_first_new_idx']}"
        )
        wx, wy = case["expect_anchor"]
        assert abs(ins.anchor_x - wx) < 1e-2 and abs(ins.anchor_y - wy) < 1e-2, (
            f"{name}: anchor=({ins.anchor_x}, {ins.anchor_y}), expected ({wx}, {wy})"
        )
        want = [_cmd_from_json(c) for c in case["expect_commands"]]
        _assert_cmds_close(ins.commands, want, name, tol=1e-2)


def test_shared_path_project_corpus():
    """Shared corpus ``test_fixtures/algorithms/path_project.json``."""
    import json

    path = os.path.join(_REPO_ROOT, "test_fixtures", "algorithms", "path_project.json")
    with open(path, encoding="utf-8") as fh:
        raw = json.load(fh)
    vectors = raw if isinstance(raw, list) else raw["vectors"]
    vectors = [v for v in vectors if not v.get("_skip", False)]

    checked = 0
    for tc in vectors:
        fn = tc["function"]
        a = tc["args"]
        scale = tc.get("scale", 1.0)
        if fn == "closest_on_line":
            dist, t = path_ops.closest_on_line(*a)
        elif fn == "closest_on_cubic":
            dist, t = path_ops.closest_on_cubic(*a)
        else:
            raise AssertionError(f"Unknown path_project function: {fn}")
        want = tc["expected"]
        assert set(want.keys()) == {"distance_over_scale", "t"}, (
            f"{tc['name']}: unexpected keys {sorted(want.keys())}"
        )
        got_d = dist / scale
        assert math.isfinite(got_d) and math.isfinite(t), (
            f"{tc['name']}: non-finite result ({got_d}, {t})"
        )
        assert abs(got_d - want["distance_over_scale"]) <= 1e-9, (
            f"{tc['name']}: distance_over_scale {got_d} != {want['distance_over_scale']}"
        )
        assert abs(t - want["t"]) <= 1e-9, (
            f"{tc['name']}: t {t} != {want['t']}"
        )
        checked += 1
    assert checked >= 7, f"expected >= 7 vectors, checked {checked}"
