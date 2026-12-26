"""Shared parity corpus (``test_fixtures/algorithms/path_handle_behind_non_cubic.json``)
for Item 316: handles behind Q/S/T/A segments and local-space delta mapping in
``Controller.move_path_handle``.

Twin runners:
- Rust: ``jas_dioxus/src/geometry/element.rs::path_handle_behind_non_cubic_corpus``
- Swift: ``JasSwift/Tests/Geometry/MovePathCommandPointsTests.swift::pathHandleBehindNonCubicCorpus``
"""

from __future__ import annotations

import json
import os
import sys

_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
_JAS = os.path.join(_ROOT, "jas")
if _JAS not in sys.path:
    sys.path.insert(0, _JAS)

from document.controller import Controller
from document.model import Model
from geometry.element import (
    ArcTo,
    CurveTo,
    LineTo,
    MoveTo,
    Path,
    QuadTo,
    SmoothCurveTo,
    SmoothQuadTo,
    convert_corner_to_smooth,
    convert_smooth_to_corner,
    is_smooth_point,
    move_path_handle,
    move_path_handle_independent,
    path_handle_positions,
)
from geometry.svg import svg_to_document

_FIXTURE = os.path.join(
    _ROOT, "test_fixtures", "algorithms", "path_handle_behind_non_cubic.json"
)


def _cmd_from_json(c: dict):
    op = c["op"]
    if op == "L":
        return LineTo(c["x"], c["y"])
    if op == "C":
        return CurveTo(c["x1"], c["y1"], c["x2"], c["y2"], c["x"], c["y"])
    if op == "Q":
        return QuadTo(c["x1"], c["y1"], c["x"], c["y"])
    if op == "S":
        return SmoothCurveTo(c["x2"], c["y2"], c["x"], c["y"])
    if op == "T":
        return SmoothQuadTo(c["x"], c["y"])
    if op == "A":
        return ArcTo(c["rx"], c["ry"], c["rotation"], c["large_arc"], c["sweep"], c["x"], c["y"])
    raise ValueError(f"unexpected op {op!r}")


def _pt_close(got, want, label: str, tol: float = 1e-6):
    if want is None:
        assert got is None, f"{label}: expected None, got {got!r}"
    else:
        assert got is not None, f"{label}: expected {want!r}, got None"
        assert abs(got[0] - want[0]) < tol and abs(got[1] - want[1]) < tol, (
            f"{label}: {got!r} != {want!r}"
        )


def test_path_handle_behind_non_cubic_corpus():
    with open(_FIXTURE, encoding="utf-8") as f:
        data = json.load(f)

    nxt = CurveTo(95.0, 80.0, 115.0, 80.0, 130.0, 60.0)
    for case in data["handle_ops_cases"]:
        name = case["name"]
        inc = _cmd_from_json(case["incoming"])
        d = (MoveTo(20.0, 60.0), inc, nxt)
        p = Path(d=d)

        h_in, h_out = path_handle_positions(d, 1)
        _pt_close(h_in, case["expect_in"], f"{name}.pos.in")
        _pt_close(h_out, case["expect_out"], f"{name}.pos.out")
        assert is_smooth_point(d, 1), f"{name}: expected smooth"

        moved = move_path_handle(p, 1, "out", 10.0, -15.0)
        assert isinstance(moved.d[2], CurveTo)
        _pt_close((moved.d[2].x1, moved.d[2].y1), (105.0, 65.0), f"{name}.move.out")
        in_changed = moved.d[:2] != d[:2]
        assert in_changed == case["expect_in_changes_on_out_drag"], (
            f"{name}: incoming changed={in_changed}, expected {case['expect_in_changes_on_out_drag']}"
        )

        indep = move_path_handle_independent(p, 1, "out", 10.0, -15.0)
        assert isinstance(indep.d[2], CurveTo)
        _pt_close((indep.d[2].x1, indep.d[2].y1), (105.0, 65.0), f"{name}.indep.out")
        assert indep.d[:2] == d[:2], f"{name}: cusp drag changed incoming segment"

        corner = convert_smooth_to_corner(p, 1)
        assert not is_smooth_point(corner.d, 1), f"{name}: smooth->corner stayed smooth"
        assert path_handle_positions(corner.d, 1) == (None, None), f"{name}: handles remained"

        smooth = convert_corner_to_smooth(corner, 1, 90.0, 70.0)
        sh_in, sh_out = path_handle_positions(smooth.d, 1)
        _pt_close(sh_in, case["expect_smooth_in_after_corner_to_smooth"], f"{name}.smooth.in")
        _pt_close(sh_out, (90.0, 70.0), f"{name}.smooth.out")

        # Also convert_corner_to_smooth when outgoing segment is a LineTo.
        p_line = Path(d=(MoveTo(20.0, 60.0), inc, LineTo(130.0, 60.0)))
        smooth_line = convert_corner_to_smooth(p_line, 1, 90.0, 70.0)
        _, sl_out = path_handle_positions(smooth_line.d, 1)
        _pt_close(sl_out, (90.0, 70.0), f"{name}.smooth_line.out")

        # Order 345(b): convert_corner_to_smooth on a LineTo that stands AFTER
        # Q/S/T/A (anchor_idx = 2) must read its first control point from inc's endpoint.
        smooth_after = convert_corner_to_smooth(p_line, 2, 140.0, 75.0)
        assert isinstance(smooth_after.d[2], CurveTo), f"{name}.after_line expected CurveTo"
        _pt_close((smooth_after.d[2].x1, smooth_after.d[2].y1), case["expect_line_after_incoming_c1"], f"{name}.after_line.c1")
        _pt_close((smooth_after.d[2].x2, smooth_after.d[2].y2), case["expect_line_after_incoming_c2"], f"{name}.after_line.c2")

    for case in data["controller_rotated_cases"]:
        name = case["name"]
        doc = svg_to_document(case["svg"])
        m = Model(document=doc)
        c = Controller(m)
        path = tuple(case["path"])
        c.move_path_handle(path, case["anchor_idx"], case["handle_type"], case["dx"], case["dy"])
        pe = m.document.get_element(path)
        assert isinstance(pe, Path)
        _, got_out = path_handle_positions(pe.d, case["anchor_idx"])
        _pt_close(got_out, case["expect_out"], f"{name}.ctrl.out", tol=1e-4)
