"""Arrangement primitive tests.

Mirrors jas_dioxus/src/algorithms/arrangement.rs (all 11 unit tests, name for
name, assertion for assertion) plus one off-axis T-junction bit-exactness arm
and the shared `arrangement.json` family.
"""

from __future__ import annotations

import json
import pathlib

import pytest

from algorithms.arrangement import add_or_find_vertex, split_points


def test_proper_crossing_reports_interior_parameters():
    pts = split_points((0.0, 0.0), (10.0, 10.0), (10.0, 0.0), (0.0, 10.0))
    assert len(pts) == 1
    p, s, t = pts[0]
    assert abs(p[0] - 5.0) < 1e-12 and abs(p[1] - 5.0) < 1e-12
    assert abs(s - 0.5) < 1e-12
    assert abs(t - 0.5) < 1e-12


def test_t_junction_reports_the_exact_touching_endpoint():
    # b's start (5,0) sits in the interior of a. The reported
    # point must be b1 itself, bit-exact, not 5.0000000001.
    pts = split_points((0.0, 0.0), (10.0, 0.0), (5.0, 0.0), (5.0, 5.0))
    assert len(pts) == 1
    p, s, t = pts[0]
    assert p == (5.0, 0.0)
    assert abs(s - 0.5) < 1e-12
    assert t == 0.0


def test_an_off_axis_t_junction_reports_the_touching_endpoint_bit_for_bit():
    # On (0,0)-(3,7), b starts at b1 = (3*(3/7), 7*(3/7)) and runs
    # perpendicular to a. Recomputing a1 + s * (a2 - a1) gives
    # x = 1.2857142857142858 rather than b1[0] = 1.2857142857142856, so only
    # the exact endpoint pick passes.
    a1 = (0.0, 0.0)
    a2 = (3.0, 7.0)
    b1 = (3.0 * (3.0 / 7.0), 7.0 * (3.0 / 7.0))
    assert b1 == (1.2857142857142856, 3.0)
    b2 = (b1[0] - 7.0, b1[1] + 3.0)
    pts = split_points(a1, a2, b1, b2)
    assert len(pts) == 1
    p, s, t = pts[0]
    assert p == b1
    assert abs(s - 3.0 / 7.0) < 1e-12
    assert t == 0.0


def test_endpoint_coincidence_is_reported_at_the_shared_vertex():
    pts = split_points((0.0, 0.0), (10.0, 0.0), (0.0, 0.0), (0.0, 10.0))
    assert len(pts) == 1
    assert pts[0][0] == (0.0, 0.0)
    assert pts[0][1] == 0.0
    assert pts[0][2] == 0.0


def test_parallel_but_not_collinear_pair_has_no_split_points():
    assert split_points((0.0, 0.0), (10.0, 0.0), (0.0, 1.0), (10.0, 1.0)) == []


def test_crossing_outside_both_segments_has_no_split_points():
    # The lines meet at (20,0), beyond the end of both segments.
    assert split_points((0.0, 0.0), (10.0, 0.0), (30.0, 10.0), (25.0, 5.0)) == []


def test_collinear_partial_overlap_reports_both_overlap_ends():
    # a covers x in [0,10]; b covers x in [4,20]. Overlap [4,10].
    pts = split_points((0.0, 0.0), (10.0, 0.0), (4.0, 0.0), (20.0, 0.0))
    assert len(pts) == 2
    assert pts[0][0] == (4.0, 0.0)
    assert abs(pts[0][1] - 0.4) < 1e-12
    assert pts[0][2] == 0.0
    assert pts[1][0] == (10.0, 0.0)
    assert pts[1][1] == 1.0
    assert abs(pts[1][2] - 0.375) < 1e-12


def test_collinear_reversed_overlap_reports_both_overlap_ends():
    # Same spans as above but b runs the other way; the answer
    # must not depend on b's direction.
    pts = split_points((0.0, 0.0), (10.0, 0.0), (20.0, 0.0), (4.0, 0.0))
    assert len(pts) == 2
    assert pts[0][0] == (4.0, 0.0)
    assert pts[1][0] == (10.0, 0.0)


def test_collinear_contained_span_reports_the_inner_ends():
    # b sits strictly inside a: both of b's endpoints split a.
    pts = split_points((0.0, 0.0), (10.0, 0.0), (3.0, 0.0), (7.0, 0.0))
    assert len(pts) == 2
    assert pts[0][0] == (3.0, 0.0)
    assert pts[1][0] == (7.0, 0.0)


def test_collinear_touching_at_one_point_reports_one_point():
    # a covers [0,10], b covers [10,20]: they meet only at x=10.
    pts = split_points((0.0, 0.0), (10.0, 0.0), (10.0, 0.0), (20.0, 0.0))
    assert len(pts) == 1
    assert pts[0][0] == (10.0, 0.0)


def test_collinear_disjoint_spans_have_no_split_points():
    assert split_points((0.0, 0.0), (10.0, 0.0), (20.0, 0.0), (30.0, 0.0)) == []


def test_collinear_full_retrace_reports_both_endpoints():
    # A segment and its exact reverse — the collinear self-overlap
    # that a retraced spike produces.
    pts = split_points((5.0, 10.0), (5.0, 5.0), (5.0, 5.0), (5.0, 10.0))
    assert len(pts) == 2
    assert pts[0][0] == (5.0, 10.0)
    assert pts[1][0] == (5.0, 5.0)


def test_shared_arrangement_corpus():
    """Every vector of the shared family, which Rust and Swift also answer."""
    path = (
        pathlib.Path(__file__).resolve().parents[2]
        / "test_fixtures" / "algorithms" / "arrangement.json"
    )
    data = json.loads(path.read_text(encoding="utf-8"))
    ran = {"split_points": 0, "add_or_find_vertex": 0}
    for v in data["vectors"]:
        ran[v["function"]] += 1
        if v["function"] == "split_points":
            got = split_points(*map(tuple, v["a"]), *map(tuple, v["b"]))
            want = [(tuple(p["p"]), p["s"], p["t"]) for p in v["expected"]["points"]]
            flat = lambda pts: [n for (x, y), s, t in pts for n in (x, y, s, t)]  # noqa: E731
            assert flat(got) == pytest.approx(flat(want), abs=data["tolerance"]), v["name"]
        else:
            verts = [tuple(p) for p in v["vertices"]]
            indices = [add_or_find_vertex(verts, tuple(p)) for p in v["points"]]
            assert indices == v["expected"]["indices"], v["name"]
            assert verts == [tuple(p) for p in v["expected"]["vertices"]], v["name"]
    assert min(ran.values()) > 0, ran
