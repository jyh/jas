"""Boolean ops tests. Mirrors jas_dioxus/src/algorithms/boolean.rs."""

from __future__ import annotations

import json
import math
import pathlib

from algorithms.boolean import (
    PolyFillRule,
    boolean_union,
    boolean_intersect,
    boolean_subtract,
    boolean_exclude,
    boolean_union_ruled,
    boolean_intersect_ruled,
    boolean_subtract_ruled,
    boolean_exclude_ruled,
    _drop_neighbouring_points,
)
from algorithms import boolean_normalize


# ---------------------------------------------------------------------------
# Region helpers
# ---------------------------------------------------------------------------

EPS = 1e-9


def ring_signed_area(ring):
    n = len(ring)
    if n < 3:
        return 0.0
    s = 0.0
    for i in range(n):
        x1, y1 = ring[i]
        x2, y2 = ring[(i + 1) % n]
        s += x1 * y2 - x2 * y1
    return s / 2.0


def point_in_ring(ring, pt):
    px, py = pt
    n = len(ring)
    if n < 3:
        return False
    inside = False
    j = n - 1
    for i in range(n):
        xi, yi = ring[i]
        xj, yj = ring[j]
        if ((yi > py) != (yj > py)
                and px < (xj - xi) * (py - yi) / (yj - yi) + xi):
            inside = not inside
        j = i
    return inside


def polygon_set_area(ps):
    total = 0.0
    for i, ring in enumerate(ps):
        a = abs(ring_signed_area(ring))
        depth = 0
        if ring:
            pt = ring[0]
            for j, other in enumerate(ps):
                if i != j and point_in_ring(other, pt):
                    depth += 1
        if depth % 2 == 0:
            total += a
        else:
            total -= a
    return total


def point_in_polygon_set(ps, pt):
    return sum(1 for r in ps if point_in_ring(r, pt)) % 2 == 1


def polygon_set_bbox(ps):
    min_x = math.inf
    min_y = math.inf
    max_x = -math.inf
    max_y = -math.inf
    any_pt = False
    for ring in ps:
        for x, y in ring:
            if x < min_x:
                min_x = x
            if y < min_y:
                min_y = y
            if x > max_x:
                max_x = x
            if y > max_y:
                max_y = y
            any_pt = True
    if not any_pt:
        return None
    return (min_x, min_y, max_x - min_x, max_y - min_y)


def approx_eq(a, b):
    return abs(a - b) < EPS


def assert_region(actual, expected_area, *, inside=(), outside=(), bbox=None):
    area = polygon_set_area(actual)
    assert approx_eq(area, expected_area), \
        f"area mismatch: expected {expected_area}, got {area}, rings: {actual}"
    for pt in inside:
        assert point_in_polygon_set(actual, pt), f"point {pt} should be inside {actual}"
    for pt in outside:
        assert not point_in_polygon_set(actual, pt), f"point {pt} should be outside {actual}"
    if bbox is not None and expected_area > EPS:
        act = polygon_set_bbox(actual)
        assert act is not None
        assert all(approx_eq(a, e) for a, e in zip(act, bbox)), \
            f"bbox mismatch: expected {bbox}, got {act}"


def assert_empty(actual):
    area = sum(abs(ring_signed_area(r)) for r in actual)
    assert area < EPS, f"expected empty, got area {area}, rings: {actual}"


# ---------------------------------------------------------------------------
# Fixtures
# ---------------------------------------------------------------------------


def square_a():
    return [[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]]


def square_b_overlap():
    return [[(5.0, 5.0), (15.0, 5.0), (15.0, 15.0), (5.0, 15.0)]]


def square_disjoint():
    return [[(20.0, 0.0), (30.0, 0.0), (30.0, 10.0), (20.0, 10.0)]]


def square_inside():
    return [[(3.0, 3.0), (7.0, 3.0), (7.0, 7.0), (3.0, 7.0)]]


def square_edge_touching():
    return [[(10.0, 0.0), (20.0, 0.0), (20.0, 10.0), (10.0, 10.0)]]


def bowtie():
    return [[(0.0, 0.0), (10.0, 10.0), (10.0, 0.0), (0.0, 10.0)]]


# ---------------------------------------------------------------------------
# Trivial cases
# ---------------------------------------------------------------------------


def test_union_disjoint():
    assert_region(boolean_union(square_a(), square_disjoint()), 200.0,
                  inside=[(5, 5), (25, 5)], outside=[(15, 5), (-1, -1)])


def test_intersect_disjoint_empty():
    assert_empty(boolean_intersect(square_a(), square_disjoint()))


def test_subtract_disjoint():
    assert_region(boolean_subtract(square_a(), square_disjoint()), 100.0,
                  inside=[(5, 5)], outside=[(25, 5)],
                  bbox=(0, 0, 10, 10))


def test_exclude_disjoint():
    assert_region(boolean_exclude(square_a(), square_disjoint()), 200.0,
                  inside=[(5, 5), (25, 5)], outside=[(15, 5)])


def test_union_identical():
    assert_region(boolean_union(square_a(), square_a()), 100.0,
                  inside=[(5, 5)], outside=[(11, 11)],
                  bbox=(0, 0, 10, 10))


def test_intersect_identical():
    assert_region(boolean_intersect(square_a(), square_a()), 100.0,
                  inside=[(5, 5)], outside=[(11, 11)],
                  bbox=(0, 0, 10, 10))


def test_subtract_identical_empty():
    assert_empty(boolean_subtract(square_a(), square_a()))


def test_exclude_identical_empty():
    assert_empty(boolean_exclude(square_a(), square_a()))


# ---------------------------------------------------------------------------
# Inner / contained
# ---------------------------------------------------------------------------


def test_union_with_inner():
    assert_region(boolean_union(square_a(), square_inside()), 100.0,
                  inside=[(5, 5), (4, 4)], outside=[(11, 11)],
                  bbox=(0, 0, 10, 10))


def test_intersect_with_inner():
    assert_region(boolean_intersect(square_a(), square_inside()), 16.0,
                  inside=[(5, 5)], outside=[(2, 2), (8, 8)],
                  bbox=(3, 3, 4, 4))


def test_subtract_inner_creates_hole():
    assert_region(boolean_subtract(square_a(), square_inside()), 84.0,
                  inside=[(1, 1), (9, 9), (1, 9), (9, 1)],
                  outside=[(5, 5)],
                  bbox=(0, 0, 10, 10))


# ---------------------------------------------------------------------------
# Overlapping
# ---------------------------------------------------------------------------


def test_union_overlapping():
    assert_region(boolean_union(square_a(), square_b_overlap()), 175.0,
                  inside=[(2, 2), (12, 12), (7, 7)],
                  outside=[(2, 12), (12, 2)],
                  bbox=(0, 0, 15, 15))


def test_intersect_overlapping():
    assert_region(boolean_intersect(square_a(), square_b_overlap()), 25.0,
                  inside=[(7, 7)], outside=[(2, 2), (12, 12)],
                  bbox=(5, 5, 5, 5))


def test_subtract_overlap_l_shape():
    assert_region(boolean_subtract(square_a(), square_b_overlap()), 75.0,
                  inside=[(2, 2), (2, 8), (8, 2)],
                  outside=[(7, 7), (12, 12)],
                  bbox=(0, 0, 10, 10))


def test_exclude_overlapping():
    assert_region(boolean_exclude(square_a(), square_b_overlap()), 150.0,
                  inside=[(2, 2), (12, 12)], outside=[(7, 7)],
                  bbox=(0, 0, 15, 15))


# ---------------------------------------------------------------------------
# Touching
# ---------------------------------------------------------------------------


def test_union_edge_touching():
    assert_region(boolean_union(square_a(), square_edge_touching()), 200.0,
                  inside=[(5, 5), (15, 5)], outside=[(-1, 5), (25, 5)],
                  bbox=(0, 0, 20, 10))


def test_intersect_edge_touching_empty():
    assert_empty(boolean_intersect(square_a(), square_edge_touching()))


# ---------------------------------------------------------------------------
# Empty operands
# ---------------------------------------------------------------------------


def test_union_with_empty():
    assert_region(boolean_union(square_a(), []), 100.0,
                  inside=[(5, 5)], outside=[(15, 5)],
                  bbox=(0, 0, 10, 10))


def test_intersect_with_empty():
    assert_empty(boolean_intersect(square_a(), []))


def test_subtract_empty_from_a():
    assert_region(boolean_subtract(square_a(), []), 100.0,
                  inside=[(5, 5)], bbox=(0, 0, 10, 10))


def test_subtract_a_from_empty():
    assert_empty(boolean_subtract([], square_a()))


# ---------------------------------------------------------------------------
# Property tests
# ---------------------------------------------------------------------------


_PROPERTY_GRID = [(i + 0.5, j + 0.5) for i in range(-2, 19) for j in range(-2, 19)]


def regions_equal(p, q):
    if not approx_eq(polygon_set_area(p), polygon_set_area(q)):
        return False
    for pt in _PROPERTY_GRID:
        if point_in_polygon_set(p, pt) != point_in_polygon_set(q, pt):
            return False
    pb = polygon_set_bbox(p)
    qb = polygon_set_bbox(q)
    if pb is None and qb is None:
        return True
    if pb is None or qb is None:
        return False
    return all(approx_eq(a, b) for a, b in zip(pb, qb))


def test_union_commutative():
    a = square_a()
    b = square_b_overlap()
    assert regions_equal(boolean_union(a, b), boolean_union(b, a))


def test_intersect_commutative():
    a = square_a()
    b = square_b_overlap()
    assert regions_equal(boolean_intersect(a, b), boolean_intersect(b, a))


def test_exclude_commutative():
    a = square_a()
    b = square_b_overlap()
    assert regions_equal(boolean_exclude(a, b), boolean_exclude(b, a))


def test_decomposition():
    a = square_a()
    b = square_b_overlap()
    lhs = boolean_union(boolean_subtract(a, b), boolean_intersect(a, b))
    assert regions_equal(lhs, a)


def test_exclude_involution():
    a = square_a()
    b = square_b_overlap()
    result = boolean_exclude(boolean_exclude(a, b), b)
    assert regions_equal(result, a)


# ---------------------------------------------------------------------------
# Associativity
# ---------------------------------------------------------------------------


def venn_a():
    return [[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]]


def venn_b():
    return [[(6.0, 0.0), (16.0, 0.0), (16.0, 10.0), (6.0, 10.0)]]


def venn_c():
    return [[(3.0, 6.0), (13.0, 6.0), (13.0, 16.0), (3.0, 16.0)]]


def test_union_associative():
    lhs = boolean_union(boolean_union(venn_a(), venn_b()), venn_c())
    rhs = boolean_union(venn_a(), boolean_union(venn_b(), venn_c()))
    assert regions_equal(lhs, rhs)


def test_intersect_associative():
    lhs = boolean_intersect(boolean_intersect(venn_a(), venn_b()), venn_c())
    rhs = boolean_intersect(venn_a(), boolean_intersect(venn_b(), venn_c()))
    assert regions_equal(lhs, rhs)


def test_exclude_associative():
    lhs = boolean_exclude(boolean_exclude(venn_a(), venn_b()), venn_c())
    rhs = boolean_exclude(venn_a(), boolean_exclude(venn_b(), venn_c()))
    assert regions_equal(lhs, rhs)


# ---------------------------------------------------------------------------
# Shared-edge regression
# ---------------------------------------------------------------------------


def test_shared_edges_all_ops():
    a = [[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]]
    b = [[(5.0, 0.0), (15.0, 0.0), (15.0, 10.0), (5.0, 10.0)]]
    assert approx_eq(polygon_set_area(boolean_union(a, b)), 150.0)
    assert approx_eq(polygon_set_area(boolean_intersect(a, b)), 50.0)
    assert approx_eq(polygon_set_area(boolean_subtract(a, b)), 50.0)
    assert approx_eq(polygon_set_area(boolean_subtract(b, a)), 50.0)
    assert approx_eq(polygon_set_area(boolean_exclude(a, b)), 100.0)


# ---------------------------------------------------------------------------
# Self-intersecting bowtie
# ---------------------------------------------------------------------------


def test_union_bowtie_with_empty():
    assert approx_eq(polygon_set_area(boolean_union(bowtie(), [])), 50.0)


def test_union_bowtie_with_covering_rect():
    rect = [[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]]
    assert approx_eq(polygon_set_area(boolean_union(bowtie(), rect)), 100.0)


def test_intersect_bowtie_bottom_half():
    rect = [[(0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (0.0, 5.0)]]
    result = boolean_intersect(bowtie(), rect)
    assert approx_eq(polygon_set_area(result), 25.0)


def test_subtract_rect_from_bowtie():
    rect = [[(0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (0.0, 5.0)]]
    result = boolean_subtract(bowtie(), rect)
    assert approx_eq(polygon_set_area(result), 25.0)


# ---------------------------------------------------------------------------
# Perturbation
# ---------------------------------------------------------------------------


def _perturbed(delta):
    a = [[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]]
    b = [[(5.0, delta), (15.0, delta), (15.0, 10.0 + delta), (5.0, 10.0 + delta)]]
    return a, b


def _check_perturbation(delta):
    a, b = _perturbed(delta)
    u_area = polygon_set_area(boolean_union(a, b))
    s_area = polygon_set_area(boolean_subtract(a, b))
    assert abs(u_area - 150.0) < 0.1, f"delta={delta}: union area {u_area}"
    assert abs(s_area - 50.0) < 0.1, f"delta={delta}: subtract area {s_area}"


def test_perturb_1e_minus_15():
    _check_perturbation(1e-15)


def test_perturb_1e_minus_10():
    _check_perturbation(1e-10)


def test_perturb_1e_minus_8():
    _check_perturbation(1e-8)


def test_perturb_1e_minus_3():
    _check_perturbation(1e-3)


# ---------------------------------------------------------------------------
# Turned shapes: every edge line shared up to rounding only
# ---------------------------------------------------------------------------


def test_turned_cells_keep_their_region_through_two_operations():
    """Sets of grid cells, turned: the region is known exactly (a set of half
    cells: a cell is cut along its rising diagonal) while the shared edges are
    collinear only up to rounding. The first operand is two overlapping rings
    read non-zero. Two operations in a row, because the second takes an operand
    with vertices the first one made. Judged at a point inside every half cell.
    Half the turns are 0, 30 or 45 degrees; at 45 a diagonal is upright up to
    rounding.

    Before 2026-12-16 this fixture gave wrong regions, and some of its unions
    never returned. The twin of the Rust and Swift tests of this name, on the
    same generator.
    """
    seed = 508

    def draw(n):
        nonlocal seed
        seed = (seed * 6364136223846793005 + 1442695040888963407) % 2**64
        return (seed >> 33) % n

    ops = [
        (lambda a, b: a | b, boolean_union_ruled),
        (lambda a, b: a & b, boolean_intersect_ruled),
        (lambda a, b: a - b, boolean_subtract_ruled),
        (lambda a, b: a ^ b, boolean_exclude_ruled),
    ]
    for trial in range(600):
        pick = draw(6)
        turn = math.radians([0, 30, 45][pick] if pick < 3 else draw(360))
        size = [10.0, 20.0, 50.0][draw(3)]
        off = float(draw(500))

        def at(x, y):
            x, y = x * size, y * size
            return (
                x * math.cos(turn) - y * math.sin(turn) + off,
                x * math.sin(turn) + y * math.cos(turn) + off,
            )

        shapes = []
        for _ in range(4):
            x, y = draw(5), draw(5)
            w, h = 1 + draw(4), 1 + draw(4)
            # A rectangle, or the triangle under the diagonal of a square.
            cut = draw(2) == 0
            r, t = x + w, y + (w if cut else h)
            cells = {
                (i, j, upper)
                for i in range(x, r)
                for j in range(y, t)
                for upper in (False, True)
                if not cut or j - y < i - x or (j - y == i - x and not upper)
            }
            corners = ((x, y), (r, y), (r, t), (x, t))[: 3 if cut else 4]
            shapes.append((cells, [[at(*c) for c in corners]]))
        first, second = draw(4), draw(4)
        cells = shapes[0][0] | shapes[1][0]
        rings, rule = shapes[0][1] + shapes[1][1], PolyFillRule.NONZERO
        for op, (more_cells, more_rings) in ((first, shapes[2]), (second, shapes[3])):
            cells = ops[op][0](cells, more_cells)
            rings = ops[op][1](rings, rule, more_rings, PolyFillRule.EVENODD)
            rule = PolyFillRule.EVENODD
        wrong = [
            (i, j, upper)
            for i in range(-1, 10)
            for j in range(-1, 10)
            for upper in (False, True)
            if point_in_polygon_set(rings, at(i + (0.3 if upper else 0.7), j + (0.7 if upper else 0.3)))
            != ((i, j, upper) in cells)
        ]
        assert not wrong, f"trial {trial}, operations {first}, {second}: {wrong} in {rings}"


def _closest_neighbours(rings):
    """The smallest distance between two consecutive points of any ring, the
    wrap included."""
    return min(
        math.dist(ring[i], ring[(i + 1) % len(ring)])
        for ring in rings
        for i in range(len(ring))
    )


def test_a_turned_corner_is_one_point():
    """Three bars on one base line, turned, joined by two unions. Each
    operation rounds to its own grid, so a corner where two edges meet only
    up to rounding came out as two points a step apart (about 5e-7 here):
    not seen when drawn, met as two anchors when the corner is dragged.
    Before 2026-12-16, 26 of these 150 did. The twin of the Rust and Swift
    tests of this name, on the same generator.
    """
    seed = 514

    def draw(n):
        nonlocal seed
        seed = (seed * 6364136223846793005 + 1442695040888963407) % 2**64
        return (seed >> 33) % n

    for trial in range(150):
        turn = math.radians([15, 20, 30, 45][draw(4)])
        c, s = math.cos(turn), math.sin(turn)

        def at(x, y):
            x, y = x - 200.0, y - 150.0
            return (x * c - y * s + 200.0, x * s + y * c + 150.0)

        bars, x = [], 80
        for _ in range(3):
            w, h = 10 * (4 + draw(8)), 10 * (3 + draw(9))
            bars.append([at(x, 200 - h), at(x + w, 200 - h), at(x + w, 200), at(x, 200)])
            x += 10 * (2 + draw(w // 10 - 2))
        rings = [bars[0]]
        for bar in bars[1:]:
            rings = boolean_union_ruled(rings, PolyFillRule.EVENODD, [bar], PolyFillRule.EVENODD)
            gap = _closest_neighbours(rings)
            assert gap > 1e-3, f"trial {trial}: two points {gap:.1e} apart in {rings}"


def test_a_point_within_four_steps_of_the_point_kept_before_it_is_dropped():
    """Four steps on both axes is the same corner; five is not. A run of
    close points is judged against the point KEPT, so it thins out rather
    than collapsing: (25, 5) is a step from (24, 4), which went, and five
    from (20, 0), which stayed. The wrap is judged too, keeping the first
    point, until the last point is far from it: in `around` the last two
    points are eight apart and both four from the first. A ring left with
    fewer than three points goes."""
    ring = [(0.0, 0.0), (4.0, 0.0), (20.0, 0.0), (24.0, 4.0), (25.0, 5.0),
            (20.0, 20.0), (0.0, 20.0), (0.0, 4.0)]
    speck = [(40.0, 40.0), (44.0, 40.0), (44.0, 44.0)]
    assert _drop_neighbouring_points([ring, speck], 1.0) == [
        [(0.0, 0.0), (20.0, 0.0), (25.0, 5.0), (20.0, 20.0), (0.0, 20.0)]
    ]
    apart = [(0.0, 0.0), (5.0, 0.0), (5.0, 5.0), (0.0, 5.0)]
    assert _drop_neighbouring_points([apart], 1.0) == [apart]
    around = [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0), (-4.0, 4.0), (4.0, -4.0)]
    assert _drop_neighbouring_points([around], 1.0) == [around[:4]]


def test_an_edge_an_operand_holds_twice_bounds_nothing():
    """Two rings of one operand that share an edge are one region across it."""
    halves = [
        [(0.0, 0.0), (5.0, 0.0), (5.0, 8.0), (0.0, 8.0)],
        [(5.0, 0.0), (9.0, 0.0), (9.0, 8.0), (5.0, 8.0)],
    ]
    inner = [[(5.0, 0.0), (7.0, 0.0), (7.0, 8.0), (5.0, 8.0)]]
    assert abs(polygon_set_area(boolean_subtract(halves, inner)) - 56.0) < EPS
    merged = boolean_union(halves, inner)
    assert abs(polygon_set_area(merged) - 72.0) < EPS
    assert len(merged) == 1


# ---------------------------------------------------------------------------
# Normalizer tests
# ---------------------------------------------------------------------------


def total_area(ps):
    return sum(abs(ring_signed_area(r)) for r in ps)


def test_normalize_simple_square_passthrough():
    input_ps = [[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]]
    out = boolean_normalize.normalize(input_ps, PolyFillRule.NONZERO)
    assert len(out) == 1
    assert approx_eq(total_area(out), 100.0)


def test_normalize_empty_yields_empty():
    assert boolean_normalize.normalize([], PolyFillRule.NONZERO) == []


def test_normalize_consecutive_duplicates():
    input_ps = [[
        (0.0, 0.0), (0.0, 0.0), (10.0, 0.0), (10.0, 10.0),
        (10.0, 10.0), (0.0, 10.0)
    ]]
    out = boolean_normalize.normalize(input_ps, PolyFillRule.NONZERO)
    assert len(out) == 1
    assert len(out[0]) == 4
    assert approx_eq(total_area(out), 100.0)


def test_normalize_figure_eight():
    input_ps = [[(0.0, 0.0), (10.0, 10.0), (10.0, 0.0), (0.0, 10.0)]]
    out = boolean_normalize.normalize(input_ps, PolyFillRule.NONZERO)
    assert len(out) == 2
    assert approx_eq(total_area(out), 50.0)
    for r in out:
        assert len(r) == 3


# ---------------------------------------------------------------------------
# Additional regression tests backported from jas_dioxus/src/algorithms/boolean.rs
# ---------------------------------------------------------------------------


def test_intersect_with_holed_polygon_preserves_hole():
    # Donut: outer 10x10 minus inner 4x4.
    donut = [
        [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)],
        [(3.0, 3.0), (7.0, 3.0), (7.0, 7.0), (3.0, 7.0)],
    ]
    # Clip rectangle covering the right half, including some of the hole.
    clip = [[(5.0, 0.0), (10.0, 0.0), (10.0, 10.0), (5.0, 10.0)]]
    result = boolean_intersect(donut, clip)
    # Right half of outer (50) minus right half of hole (8) = 42.
    assert_region(result, 42.0,
                  inside=[(6, 1), (8, 8), (9, 5)],
                  outside=[(5.5, 5), (1, 1)],
                  bbox=(5, 0, 5, 10))


def test_triangle_intersect_square_clips_corner():
    # Right triangle fully inside square_a.
    triangle = [[(0.0, 0.0), (10.0, 0.0), (0.0, 10.0)]]
    result = boolean_intersect(square_a(), triangle)
    assert_region(result, 50.0,
                  inside=[(1, 1), (3, 3)],
                  outside=[(8, 8), (6, 6)],
                  bbox=(0, 0, 10, 10))


def test_triangle_subtract_square_leaves_other_triangle():
    triangle = [[(0.0, 0.0), (10.0, 0.0), (0.0, 10.0)]]
    result = boolean_subtract(square_a(), triangle)
    assert_region(result, 50.0,
                  inside=[(8, 8), (7, 5)],
                  outside=[(1, 1), (3, 3)],
                  bbox=(0, 0, 10, 10))


def test_subtract_edge_touching_returns_a_unchanged():
    # Edge-touching means subtract removes nothing.
    result = boolean_subtract(square_a(), square_edge_touching())
    assert_region(result, 100.0,
                  inside=[(5, 5)], outside=[(15, 5)],
                  bbox=(0, 0, 10, 10))


def test_subtract_is_not_commutative():
    a = square_a()
    b = square_b_overlap()
    ab = boolean_subtract(a, b)
    ba = boolean_subtract(b, a)
    # Same area (75 each) but different regions.
    assert not regions_equal(ab, ba)


def test_subtract_is_not_associative():
    # (a - b) - b = a - b (area 75)
    # a - (b - b) = a - empty = a (area 100)
    a = square_a()
    b = square_b_overlap()
    c = square_b_overlap()
    lhs = boolean_subtract(boolean_subtract(a, b), c)
    rhs = boolean_subtract(a, boolean_subtract(b, c))
    assert not regions_equal(lhs, rhs)


def test_perturb_1e_minus_11():
    _check_perturbation(1e-11)


def test_perturb_1e_minus_6():
    _check_perturbation(1e-6)


# ---------------------------------------------------------------------------
# Pinch-split helper and shared cross-language boolean corpora
# ---------------------------------------------------------------------------


def test_first_repeated_vertex_folds_signed_zero_and_never_matches_nan():
    from algorithms.boolean import _first_repeated_vertex

    # -0.0 == 0.0: (-0.0, 0.0) repeats (0.0, 0.0) at (0, 3).
    ring_signed_zero = [
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0, 10.0),
        (-0.0, 0.0),
        (0.0, 10.0),
    ]
    assert _first_repeated_vertex(ring_signed_zero) == (0, 3)

    # NaN != NaN, even when the exact same float("nan") object appears twice.
    nan = float("nan")
    ring_nan = [
        (nan, 0.0),
        (10.0, 0.0),
        (10.0, 10.0),
        (nan, 0.0),
        (0.0, 10.0),
    ]
    assert _first_repeated_vertex(ring_nan) is None

    # A simple three-vertex ring has no repeated vertex.
    assert _first_repeated_vertex([(0.0, 0.0), (10.0, 0.0), (0.0, 10.0)]) is None


_ALGORITHMS_CORPUS_DIR = (
    pathlib.Path(__file__).resolve().parents[2] / "test_fixtures" / "algorithms"
)

BOOLEAN_CORPUS_GAPS: dict[str, str] = {}

NORMALIZE_CORPUS_GAPS: dict[str, str] = {}


def _proper_crossing(ax1, ay1, ax2, ay2, bx1, by1, bx2, by2):
    def cross(ux, uy, vx, vy):
        return ux * vy - uy * vx

    d1 = cross(bx2 - bx1, by2 - by1, ax1 - bx1, ay1 - by1)
    d2 = cross(bx2 - bx1, by2 - by1, ax2 - bx1, ay2 - by1)
    d3 = cross(ax2 - ax1, ay2 - ay1, bx1 - ax1, by1 - ay1)
    d4 = cross(ax2 - ax1, ay2 - ay1, bx2 - ax1, by2 - ay1)
    return d1 * d2 < 0 and d3 * d4 < 0


def _is_ring_simple(ring):
    """True iff no two non-adjacent edges properly cross (the harness's meaning)."""
    n = len(ring)
    if n < 3:
        return True
    for i in range(n):
        ax1, ay1 = ring[i]
        ax2, ay2 = ring[(i + 1) % n]
        for j in range(i + 2, n):
            if i == 0 and j == n - 1:
                continue
            bx1, by1 = ring[j]
            bx2, by2 = ring[(j + 1) % n]
            if _proper_crossing(ax1, ay1, ax2, ay2, bx1, by1, bx2, by2):
                return False
    return True


def _all_rings_simple(ps):
    return all(_is_ring_simple(r) for r in ps)


def _ring_has_repeated_vertex(ring):
    for i in range(len(ring)):
        for j in range(i + 1, len(ring)):
            if ring[i] == ring[j]:
                return True
    return False


def _to_polygon_set(raw):
    return [[(float(p[0]), float(p[1])) for p in ring] for ring in raw]


def _check_corpus_vector(result, expected, tol, *, check_no_repeated_vertex=False):
    failures = []
    if "ring_count" in expected and len(result) != expected["ring_count"]:
        failures.append(
            f"ring_count expected {expected['ring_count']}, got {len(result)}"
        )
    if "area" in expected:
        got_area = polygon_set_area(result)
        if abs(got_area - expected["area"]) > tol:
            failures.append(
                f"area expected {expected['area']} (+/- {tol}), got {got_area}"
            )
    if "sample_points" in expected:
        for sp in expected["sample_points"]:
            pt = (float(sp["point"][0]), float(sp["point"][1]))
            got_inside = point_in_polygon_set(result, pt)
            if got_inside != sp["inside"]:
                failures.append(
                    f"sample_point {pt} expected inside={sp['inside']}, got {got_inside}"
                )
    if "all_rings_simple" in expected:
        got_simple = _all_rings_simple(result)
        if got_simple != expected["all_rings_simple"]:
            failures.append(
                f"all_rings_simple expected {expected['all_rings_simple']}, got {got_simple}"
            )
    if check_no_repeated_vertex:
        for idx, ring in enumerate(result):
            if _ring_has_repeated_vertex(ring):
                failures.append(f"ring {idx} repeats a vertex")
    return failures


def _run_corpus_suite(fixture_name, gaps, gaps_name, runner, *, check_no_repeated_vertex):
    data = json.loads(
        (_ALGORITHMS_CORPUS_DIR / fixture_name).read_text(encoding="utf-8")
    )
    vectors = data["vectors"]
    tol = float(data["tolerance"])
    vector_names = {v["name"] for v in vectors}

    unknown_gaps = sorted(set(gaps) - vector_names)
    assert not unknown_gaps, (
        f"{gaps_name}: gap entries name no vector in {fixture_name}: {unknown_gaps}"
    )
    assert len(vectors) > len(gaps), (
        f"{fixture_name}: no vector checked ({len(vectors)} vectors, {len(gaps)} gaps)"
    )

    unlisted_failures = []
    stale_gaps = []
    for vec in vectors:
        name = vec["name"]
        result = runner(vec)
        failures = _check_corpus_vector(
            result,
            vec["expected"],
            tol,
            check_no_repeated_vertex=check_no_repeated_vertex,
        )
        if name in gaps:
            if not failures:
                stale_gaps.append(name)
        elif failures:
            unlisted_failures.append(f"{name}: {'; '.join(failures)}")

    assert not unlisted_failures, (
        f"{fixture_name}: unlisted failures ({len(unlisted_failures)}):\n  "
        + "\n  ".join(unlisted_failures)
    )
    assert not stale_gaps, (
        f"stale {gaps_name} entries (they now pass): {stale_gaps}"
    )


def _declared_rule(vector, key) -> PolyFillRule:
    """Read an operand's declared fill rule; absent means even-odd, matching
    Rust's ``parse_fill_rule`` in ``algorithm_roundtrip.rs``, and any other
    value raises ``ValueError``.
    """
    if key not in vector:
        return PolyFillRule.EVENODD
    return PolyFillRule(vector[key])


def test_shared_boolean_corpus():
    dispatch = {
        "union": boolean_union_ruled,
        "intersect": boolean_intersect_ruled,
        "subtract": boolean_subtract_ruled,
        "exclude": boolean_exclude_ruled,
    }

    def run_vec(vec):
        fn = dispatch[vec["function"]]
        return fn(
            _to_polygon_set(vec["a"]),
            _declared_rule(vec, "a_fill_rule"),
            _to_polygon_set(vec["b"]),
            _declared_rule(vec, "b_fill_rule"),
        )

    _run_corpus_suite(
        "boolean.json",
        BOOLEAN_CORPUS_GAPS,
        "BOOLEAN_CORPUS_GAPS",
        run_vec,
        check_no_repeated_vertex=True,
    )


def test_shared_boolean_normalize_corpus():
    def run_vec(vec):
        return boolean_normalize.normalize(
            _to_polygon_set(vec["input"]),
            _declared_rule(vec, "fill_rule"),
        )

    _run_corpus_suite(
        "boolean_normalize.json",
        NORMALIZE_CORPUS_GAPS,
        "NORMALIZE_CORPUS_GAPS",
        run_vec,
        check_no_repeated_vertex=False,
    )
