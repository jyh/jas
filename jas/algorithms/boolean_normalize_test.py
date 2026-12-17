"""Ring normalizer tests.

Mirrors jas_dioxus/src/algorithms/boolean_normalize.rs (all 24 unit tests,
name for name, assertion for assertion).
"""

from __future__ import annotations

from algorithms.arrangement import split_points
from algorithms.boolean import PolyFillRule
from algorithms.boolean_normalize import normalize


def _ring_signed_area(ring):
    n = len(ring)
    if n < 3:
        return 0.0
    total = 0.0
    for i in range(n):
        x1, y1 = ring[i]
        x2, y2 = ring[(i + 1) % n]
        total += x1 * y2 - x2 * y1
    return total / 2.0


def _total_area(ps):
    return sum(abs(_ring_signed_area(r)) for r in ps)


def _canonical(ring):
    """Rotate a ring so its lexicographically smallest vertex comes first."""
    n = len(ring)
    best = 0
    for i in range(1, n):
        bx, by = ring[best]
        x, y = ring[i]
        if x < bx or (x == bx and y < by):
            best = i
    return [ring[(best + k) % n] for k in range(n)]


def _signed_areas(ps):
    return sorted(_ring_signed_area(r) for r in ps)


def _is_simple(ring):
    """True if no two non-adjacent edges of `ring` meet."""
    n = len(ring)
    for i in range(n):
        for j in range(i + 1, n):
            adjacent = j == i + 1 or (i == 0 and j == n - 1)
            pts = split_points(
                ring[i],
                ring[(i + 1) % n],
                ring[j],
                ring[(j + 1) % n],
            )
            if adjacent:
                if len(pts) != 1:
                    return False
            elif pts:
                return False
    return True


# ----------- Simple rings (pass through) -----------


def test_simple_square_passes_through():
    inp = [[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]]
    out = normalize(inp, PolyFillRule.NONZERO)
    assert len(out) == 1
    assert abs(_total_area(out) - 100.0) < 1e-9


def test_simple_triangle_passes_through():
    inp = [[(0.0, 0.0), (10.0, 0.0), (5.0, 10.0)]]
    out = normalize(inp, PolyFillRule.NONZERO)
    assert len(out) == 1
    assert abs(_total_area(out) - 50.0) < 1e-9


def test_cw_square_passes_through_preserving_signed_area():
    inp = [[(0.0, 0.0), (0.0, 10.0), (10.0, 10.0), (10.0, 0.0)]]
    out = normalize(inp, PolyFillRule.NONZERO)
    assert len(out) == 1
    assert out[0] == inp[0]
    assert abs(_signed_areas(out)[0] + 100.0) < 1e-9
    assert abs(_total_area(out) - 100.0) < 1e-9


# ----------- Degenerate input -----------


def test_empty_input_yields_empty_output():
    out = normalize([], PolyFillRule.NONZERO)
    assert out == []


def test_ring_with_fewer_than_three_vertices_is_dropped():
    inp = [[(0.0, 0.0), (10.0, 0.0)]]
    out = normalize(inp, PolyFillRule.NONZERO)
    assert out == []


def test_ring_with_consecutive_duplicates_is_deduped():
    inp = [[
        (0.0, 0.0),
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0, 10.0),
        (10.0, 10.0),
        (0.0, 10.0),
    ]]
    out = normalize(inp, PolyFillRule.NONZERO)
    assert len(out) == 1
    assert len(out[0]) == 4
    assert abs(_total_area(out) - 100.0) < 1e-9


def test_ring_collapsing_to_single_point_is_dropped():
    inp = [[(5.0, 5.0), (5.0, 5.0), (5.0, 5.0), (5.0, 5.0)]]
    out = normalize(inp, PolyFillRule.NONZERO)
    assert out == []


# ----------- Single self-intersection -----------


def test_figure_eight_becomes_two_simple_triangles():
    inp = [[(0.0, 0.0), (10.0, 10.0), (10.0, 0.0), (0.0, 10.0)]]
    out = normalize(inp, PolyFillRule.NONZERO)
    assert len(out) == 2, f"figure-8 should split into two triangles: {out!r}"
    total = _total_area(out)
    assert abs(total - 50.0) < 1e-9, (
        f"expected total area 50, got {total} (rings: {out!r})"
    )
    for r in out:
        assert len(r) == 3, f"expected triangle, got {r!r}"


# ----------- Degenerate class: T-junction self-touch -----------


def test_t_junction_self_intersection():
    inp = [[
        (0.0, 0.0),
        (5.0, 5.0),
        (10.0, 10.0),
        (10.0, 0.0),
        (0.0, 10.0),
    ]]
    out = normalize(inp, PolyFillRule.NONZERO)
    assert len(out) == 2, f"expected two lobes, got {out!r}"
    areas = _signed_areas(out)
    assert abs(areas[0] - 25.0) < 1e-9, f"areas: {areas!r}"
    assert abs(areas[1] - 25.0) < 1e-9, f"areas: {areas!r}"
    got = sorted(_canonical(r) for r in out)
    assert got == [
        [(0.0, 0.0), (5.0, 5.0), (0.0, 10.0)],
        [(5.0, 5.0), (10.0, 0.0), (10.0, 10.0)],
    ]
    for r in out:
        assert _is_simple(r), f"output ring not simple: {r!r}"


def test_pinch_at_a_revisited_vertex_splits_into_two_lobes():
    inp = [[
        (0.0, 0.0),
        (5.0, 5.0),
        (10.0, 0.0),
        (10.0, 10.0),
        (5.0, 5.0),
        (0.0, 10.0),
    ]]
    out = normalize(inp, PolyFillRule.NONZERO)
    assert len(out) == 2, f"expected two lobes, got {out!r}"
    assert abs(_total_area(out) - 50.0) < 1e-9
    for r in out:
        assert len(r) == 3, f"expected a triangle, got {r!r}"
        assert _is_simple(r)


# ----------- Degenerate class: collinear self-overlap -----------


def test_collinear_self_retrace():
    inp = [[
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0, 10.0),
        (5.0, 10.0),
        (5.0, 5.0),
        (5.0, 10.0),
        (0.0, 10.0),
    ]]
    out = normalize(inp, PolyFillRule.NONZERO)
    assert len(out) == 1, f"expected one ring, got {out!r}"
    assert _canonical(out[0]) == [
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0, 10.0),
        (5.0, 10.0),
        (0.0, 10.0),
    ]
    areas = _signed_areas(out)
    assert abs(areas[0] - 100.0) < 1e-9, f"areas: {areas!r}"
    assert _is_simple(out[0])


# ----------- Degenerate class: retrograde loop -----------


def test_retrograde_loop_cancels_under_non_zero_winding():
    inp = [[
        (0.0, 0.0),
        (5.0, 2.0),
        (5.0, 4.0),
        (7.0, 4.0),
        (7.0, 2.0),
        (5.0, 2.0),
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0, 10.0),
        (0.0, 10.0),
    ]]
    out = normalize(inp, PolyFillRule.NONZERO)
    assert len(out) == 2, f"expected square + hole, got {out!r}"
    areas = _signed_areas(out)
    assert abs(areas[0] + 4.0) < 1e-9, f"areas: {areas!r}"
    assert abs(areas[1] - 100.0) < 1e-9, f"areas: {areas!r}"
    assert abs(sum(areas) - 96.0) < 1e-9
    got = sorted(_canonical(r) for r in out)
    assert got == [
        [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)],
        [(5.0, 2.0), (5.0, 4.0), (7.0, 4.0), (7.0, 2.0)],
    ]
    for r in out:
        assert _is_simple(r), f"output ring not simple: {r!r}"


def test_co_rotating_spliced_loop_fuses_into_one_ring():
    inp = [[
        (0.0, 0.0),
        (5.0, 2.0),
        (7.0, 2.0),
        (7.0, 4.0),
        (5.0, 4.0),
        (5.0, 2.0),
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0, 10.0),
        (0.0, 10.0),
    ]]
    out = normalize(inp, PolyFillRule.NONZERO)
    assert len(out) == 1, f"expected one ring, got {out!r}"
    assert _canonical(out[0]) == [
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0, 10.0),
        (0.0, 10.0),
    ]
    assert abs(_signed_areas(out)[0] - 100.0) < 1e-9


# ---------- Inter-ring winding cancellation: THE CARRIED RULE ----------


def test_nested_co_oriented_rings_are_a_hole_under_even_odd():
    outer = [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)]
    inner = [(5.0, 5.0), (15.0, 5.0), (15.0, 15.0), (5.0, 15.0)]
    out = normalize([list(outer), list(inner)], PolyFillRule.EVENODD)
    assert out == [outer, inner]


def test_nested_co_oriented_rings_fill_solid_under_non_zero():
    outer = [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)]
    inner = [(5.0, 5.0), (15.0, 5.0), (15.0, 15.0), (5.0, 15.0)]
    out = normalize([outer, inner], PolyFillRule.NONZERO)
    assert len(out) == 1, f"expected one solid ring, got {out!r}"
    assert _canonical(out[0]) == [
        (0.0, 0.0),
        (20.0, 0.0),
        (20.0, 20.0),
        (0.0, 20.0),
    ]
    assert abs(_signed_areas(out)[0] - 400.0) < 1e-9


def test_nested_opposed_rings_are_a_hole_under_both_rules():
    outer = [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)]
    inner = [(5.0, 5.0), (5.0, 15.0), (15.0, 15.0), (15.0, 5.0)]
    for rule in (PolyFillRule.EVENODD, PolyFillRule.NONZERO):
        out = normalize([list(outer), list(inner)], rule)
        assert out == [outer, inner], f"rule {rule!r} disturbed a canonical donut"


def test_overlapping_rings_are_a_symmetric_difference_under_even_odd():
    a = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]
    b = [(5.0, 5.0), (15.0, 5.0), (15.0, 15.0), (5.0, 15.0)]
    out = normalize([list(a), list(b)], PolyFillRule.EVENODD)
    assert out == [a, b]


def test_overlapping_rings_are_a_union_under_non_zero():
    a = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]
    b = [(5.0, 5.0), (15.0, 5.0), (15.0, 15.0), (5.0, 15.0)]
    out = normalize([a, b], PolyFillRule.NONZERO)
    assert len(out) == 1, f"expected one union ring, got {out!r}"
    assert _canonical(out[0]) == [
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0, 5.0),
        (15.0, 5.0),
        (15.0, 15.0),
        (5.0, 15.0),
        (5.0, 10.0),
        (0.0, 10.0),
    ]
    assert abs(_signed_areas(out)[0] - 175.0) < 1e-9
    assert _is_simple(out[0])


def test_rings_sharing_a_collinear_edge_stay_two_under_even_odd():
    a = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]
    b = [(10.0, 0.0), (20.0, 0.0), (20.0, 10.0), (10.0, 10.0)]
    out = normalize([list(a), list(b)], PolyFillRule.EVENODD)
    assert out == [a, b]


def test_rings_sharing_a_collinear_edge_fuse_under_non_zero():
    a = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]
    b = [(10.0, 0.0), (20.0, 0.0), (20.0, 10.0), (10.0, 10.0)]
    out = normalize([a, b], PolyFillRule.NONZERO)
    assert len(out) == 1, f"expected one fused ring, got {out!r}"
    assert _canonical(out[0]) == [
        (0.0, 0.0),
        (10.0, 0.0),
        (20.0, 0.0),
        (20.0, 10.0),
        (10.0, 10.0),
        (0.0, 10.0),
    ]
    assert abs(_signed_areas(out)[0] - 200.0) < 1e-9
    assert _is_simple(out[0])


def test_disjoint_rings_take_the_fast_path_untouched_under_both_rules():
    a = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]
    b = [(20.0, 0.0), (30.0, 0.0), (30.0, 10.0), (20.0, 10.0)]
    for rule in (PolyFillRule.EVENODD, PolyFillRule.NONZERO):
        out = normalize([list(a), list(b)], rule)
        assert out == [a, b], f"rule {rule!r}"


def test_a_degenerate_ring_does_not_take_its_siblings_with_it():
    a = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]
    flat = [(20.0, 0.0), (25.0, 0.0), (30.0, 0.0)]

    eo = normalize([list(a), list(flat)], PolyFillRule.EVENODD)
    assert eo == [a]

    nz = normalize([list(a), list(flat)], PolyFillRule.NONZERO)
    assert len(nz) == 1, f"expected the square alone, got {nz!r}"
    assert _canonical(nz[0]) == _canonical(a)
    assert abs(_signed_areas(nz)[0] - 100.0) < 1e-9


def test_a_multiply_wound_ring_is_a_rule_disagreement_too():
    twice = [[
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0, 10.0),
        (0.0, 10.0),
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0, 10.0),
        (0.0, 10.0),
    ]]

    nz = normalize(twice, PolyFillRule.NONZERO)
    assert len(nz) == 1, f"non-zero should fill it: {nz!r}"
    assert abs(_total_area(nz) - 100.0) < 1e-9

    eo = normalize(twice, PolyFillRule.EVENODD)
    assert eo == [], f"even-odd should empty it: {eo!r}"


# Three guards no other arm could see. Each arm below fails when one guard is
# weakened, and every other arm in this file passes. Derivations are in the
# same-named Rust tests.
def test_a_closed_clockwise_square_loses_only_its_closing_vertex():
    ring = [(0.0, 0.0), (0.0, 10.0), (10.0, 10.0), (10.0, 0.0)]
    for rule in (PolyFillRule.EVENODD, PolyFillRule.NONZERO):
        assert normalize([ring + [ring[0]]], rule) == [ring], rule


def test_a_hairline_spike_between_consecutive_edges_is_cut_off():
    ring = [(0.0, 0.0), (0.1, 0.0), (0.06, 1e-11), (0.06, 0.01)]
    for rule in (PolyFillRule.EVENODD, PolyFillRule.NONZERO):
        assert normalize([ring], rule) == [
            [(0.0, 0.0), (0.06, 1e-11), (0.06, 0.01)]
        ], rule


def test_a_span_whose_neighbour_is_straight_across_is_probed_short_of_it():
    inp = [
        [(0.0, 0.0), (10.0, 0.0), (10.0, 1.0), (0.0, 1.0)],
        [(4.0, -3.0), (6.0, -3.0), (6.0, 4.0), (4.0, 4.0)],
    ]
    out = normalize(inp, PolyFillRule.NONZERO)
    assert len(out) == 1, out
    assert len(out[0]) == 12, out
    assert abs(_total_area(out) - 22.0) < 1e-9, out


def test_zero_area_collinear_ring_is_dropped():
    inp = [[(0.0, 0.0), (5.0, 0.0), (10.0, 0.0)]]
    assert normalize(inp, PolyFillRule.NONZERO) == []
