"""Conform tests. Mirrors jas_dioxus/src/algorithms/conform.rs, case for case."""

from __future__ import annotations

import math

from algorithms.conform import conform, crossings, route


def _assert_conforms(sets):
    """Every pair of edges shares no interior point, or is one edge."""
    cells = [[[(int(x), int(y)) for x, y in r] for r in ps] for ps in sets]
    owned = sorted({c for ps in cells for r in ps for c in r})
    assert crossings(cells, owned) == [], "an unowned crossing is left"
    for ps in cells:
        for r in ps:
            assert route(r, owned) == r, "an edge still passes through an owned cell"


def test_an_edge_is_routed_through_a_vertex_half_a_cell_off_it():
    # (500, 1) is 0.5 above the edge (0,0)-(1000,1) at x = 500, and the cell's
    # reach across that edge is (1000 + 1) / 2 / 1000 = 0.5005.
    a = [[(0.0, 0.0), (1000.0, 1.0), (1000.0, 900.0)]]
    b = [[(500.0, 1.0), (400.0, -300.0), (600.0, -300.0)]]
    out = conform([a, b], 1.0)
    assert out[0][0] == [(0.0, 0.0), (500.0, 1.0), (1000.0, 1.0), (1000.0, 900.0)]
    assert out[1] == b
    _assert_conforms(out)


def test_a_vertex_a_whole_cell_off_an_edge_is_left_alone():
    # The edge is at y = 2 over x = 500; the vertex under it is at 1.
    a = [[(0.0, 0.0), (1000.0, 4.0), (1000.0, 900.0)]]
    b = [[(500.0, 1.0), (400.0, -300.0), (600.0, -300.0)]]
    assert conform([a, b], 1.0) == [a, b]


def test_a_corner_where_four_cells_meet_belongs_to_the_upper_right_one():
    # The edge (0,3)-(3,0) runs through the corner (1.5, 1.5) of the cells of
    # both (1,1) and (2,2), and through nothing else of them.
    a = [[(0.0, 3.0), (3.0, 0.0), (40.0, 40.0)]]
    b = [[(1.0, 1.0), (-5.0, -4.0), (-4.0, -5.0)]]
    c = [[(2.0, 2.0), (8.0, 9.0), (9.0, 8.0)]]
    out = conform([a, b, c], 1.0)
    assert out[0][0] == [(0, 3), (2, 2), (3, 0), (40, 40)]
    assert out[1:] == [b, c]
    _assert_conforms(out)


def test_two_diagonals_through_one_corner_settle():
    # All four cells round the corner (0.5, 0.5) are owned, and an edge runs
    # through that corner each way.
    a = [[(0.0, 0.0), (1.0, 1.0), (20.0, 30.0), (-30.0, -20.0)]]
    b = [[(0.0, 1.0), (1.0, 0.0), (20.0, -30.0), (-30.0, 20.0)]]
    out = conform([a, b], 1.0)
    assert out[0][0][:2] == [(0, 0), (1, 1)]
    assert out[1][0][:3] == [(0, 1), (1, 1), (1, 0)]
    _assert_conforms(out)


def test_a_crossing_puts_one_vertex_on_both_rings():
    a = [[(0.0, 0.0), (9.0, 0.0), (9.0, 9.0), (0.0, 9.0)]]
    b = [[(4.0, 4.0), (20.0, 4.0), (20.0, 6.0), (4.0, 6.0)]]
    out = conform([a, b], 1.0)
    assert out[0][0] == [(0, 0), (9, 0), (9, 4), (9, 6), (9, 9), (0, 9)]
    assert out[1][0] == [(4, 4), (9, 4), (20, 4), (20, 6), (9, 6), (4, 6)]


def test_overlapping_edges_become_the_same_edge():
    # The two long edges lie on one line through the origin before rounding,
    # slope 1/3; (100,33) and (200,67) are its grid points.
    a = [[(0.0, 0.0), (300.0, 100.0), (0.0, 400.0)]]
    b = [[(100.0, 33.0), (200.0, 67.0), (200.0, -90.0)]]
    out = conform([a, b], 1.0)
    assert out[0][0][:4] == [(0, 0), (100, 33), (200, 67), (300, 100)]
    assert out[1] == b
    _assert_conforms(out)


def test_a_sliver_closes_and_its_ring_goes():
    a = [[(0.0, 0.0), (1000.0, 0.0), (1000.0, 800.0)]]
    sliver = [[(0.0, 0.0), (1000.0, 0.0), (1000.0, 0.0)]]
    assert conform([a, sliver], 1.0) == [a, []]


def test_random_tangles_conform():
    # Two eight-cornered rings on a 13 by 13 grid: crossings land on owned
    # cells, on corners, and on each other.
    seed = 13

    def draw():
        nonlocal seed
        seed = (seed * 6364136223846793005 + 1442695040888963407) % 2**64
        return float((seed >> 33) % 13)

    for _ in range(300):
        tangle = [[(draw(), draw()) for _ in range(8)] for _ in range(2)]
        _assert_conforms(conform([tangle], 1.0))


def test_the_origin_does_not_matter():
    # 2^40 cells from zero, where an index from zero would overflow in the
    # integer types of the other two ports.
    far = float(1 << 40)
    a = [[(far, -far), (far + 90.0, -far), (far, 90.0 - far)]]
    b = [[(far + 30.0, -far), (far + 60.0, -far), (far + 45.0, -9.0 - far)]]
    out = conform([a, b], 1.0)
    assert len(out[0][0]) == 5
    assert out[0][0][1] == (far + 30.0, -far)


def test_a_point_that_is_not_a_number_does_not_raise():
    a = [[(0.0, 0.0), (math.nan, 5.0), (math.inf, -math.inf), (9.0, 9.0)]]
    conform([a], 1.0)
