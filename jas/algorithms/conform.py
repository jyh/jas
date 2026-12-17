"""Conforming: make rings that already sit on one grid meet only at shared
vertices.

Port of jas_dioxus/src/algorithms/conform.rs.

Snap-rounding moves every vertex to a grid point, which bends every edge that
is not level or upright by up to half a cell. Two edges drawn on one slanted
line therefore stop being collinear, and they cross, or nearly touch, at
angles and gaps finer than any fixed tolerance can sort out. Until 2026-12-16
the boolean sweep tried to: it split such pairs as it met them, and three
strips on one turned base line sent it into splits that made more splits
without end.

`conform` is the second half of snap rounding. Every vertex and every crossing
owns the grid cell it rounds to, and an edge that passes through an owned cell
is routed through that cell's centre. Afterwards two edges either share no
interior point or are the SAME edge, so what follows compares vertices for
equality and needs no tolerance. No edge moves by more than a cell's
half-diagonal.

Cells are half-open, lower and left sides in, so every point of the plane is in
exactly one. A crossing is therefore in one cell; that cell becomes owned; both
edges pass through it, so both are routed to its centre and share that vertex.
When a round changes nothing, no two edges cross. (With open cells an edge can
run exactly through a cell's corner and still cross there; with closed ones two
diagonals through one corner route each other without end.)
"""

from __future__ import annotations

import math
from bisect import bisect_left

Point = tuple[float, float]
Ring = list[Point]
PolygonSet = list[Ring]

# A grid cell, by its integer index from the set's lower-left corner.
Cell = tuple[int, int]

# The largest index a point can have: 1 / _SNAP_RATIO, rounded up to a power of
# two. A point further out (or not a number) is clamped, as in the Rust and
# Swift ports, where it keeps the predicates from overflowing.
_MAX_INDEX = 1 << 30

# Routing can bend an edge into a new crossing, which owns a cell, and so on.
# Each round only adds cells. Plain shapes settle in two to four, and the worst
# tangle tried, 18 points within two cells of one slanted line, took nine. The
# bound is here so that this loop, too, is seen to end.
_MAX_ROUNDS = 16


def _round_away(v: float) -> int:
    """Nearest integer, ties away from zero (Rust's and Swift's rounding)."""
    return math.floor(v + 0.5) if v >= 0.0 else math.ceil(v - 0.5)


def conform(sets: list[PolygonSet], spacing: float) -> list[PolygonSet]:
    """Conform `sets` to each other.

    Every vertex must already be a multiple of `spacing` (see `_snap_round`).
    Rings that collapse to fewer than three vertices are dropped; order and
    starting vertex are kept.
    """
    low_x = low_y = math.inf
    for ps in sets:
        for ring in ps:
            for x, y in ring:
                if x < low_x:
                    low_x = x
                if y < low_y:
                    low_y = y

    def index(v: float, low: float) -> int:
        i = (v - low) / spacing
        if not i > 0.0:  # not a number lands here too
            return 0
        return _MAX_INDEX if i >= _MAX_INDEX else _round_away(i)

    cells = [[[(index(x, low_x), index(y, low_y)) for x, y in r] for r in ps] for ps in sets]
    owned = sorted({c for ps in cells for r in ps for c in r})
    for _ in range(_MAX_ROUNDS):
        routed = [[r for r in (route(r, owned) for r in ps) if len(r) >= 3] for ps in cells]
        found = crossings(routed, owned)
        settled = not found and routed == cells
        cells = routed
        if settled:
            break
        owned = sorted(owned + found)
    return [
        [[(low_x + i * spacing, low_y + j * spacing) for i, j in r] for r in ps] for ps in cells
    ]


def _passes_through(a: Cell, b: Cell, c: Cell) -> bool:
    """Does the edge a-b pass through the unit cell centred on `c`, its lower and
    left sides included?

    Between the ends on both axes, and either closer to the line than the
    cell's reach across it, or exactly at that reach with the line through the
    lower-left corner.
    """
    if not (
        min(a[0], b[0]) <= c[0] <= max(a[0], b[0])
        and min(a[1], b[1]) <= c[1] <= max(a[1], b[1])
    ):
        return False
    dx, dy = b[0] - a[0], b[1] - a[1]
    off = 2 * (dx * (c[1] - a[1]) - dy * (c[0] - a[0]))
    reach = abs(dx) + abs(dy)
    return abs(off) < reach or (abs(off) == reach and off == dx - dy)


def route(ring: list[Cell], owned: list[Cell]) -> list[Cell]:
    """`ring` with every edge routed through the owned cells it passes.

    `owned` is sorted. Consecutive repeats are dropped, the wrap included.
    """
    out: list[Cell] = []
    for i, a in enumerate(ring):
        b = ring[(i + 1) % len(ring)]
        lo = bisect_left(owned, (min(a[0], b[0]), -1))
        hi = bisect_left(owned, (max(a[0], b[0]) + 1, -1))
        on = [c for c in owned[lo:hi] if c != a and c != b and _passes_through(a, b, c)]
        on.sort(
            key=lambda c: ((c[0] - a[0]) * (b[0] - a[0]) + (c[1] - a[1]) * (b[1] - a[1]), c)
        )
        for c in [a, *on]:
            if not out or out[-1] != c:
                out.append(c)
    while len(out) > 1 and out[0] == out[-1]:
        out.pop()
    return out


def crossings(sets: list[list[list[Cell]]], owned: list[Cell]) -> list[Cell]:
    """The cells, not yet owned, where two edges cross."""
    edges = sorted(
        {
            (min(r[i], r[(i + 1) % len(r)]), max(r[i], r[(i + 1) % len(r)]))
            for ps in sets
            for r in ps
            for i in range(len(r))
        }
    )
    known = set(owned)
    found: set[Cell] = set()
    for i, (a, b) in enumerate(edges):
        for j in range(i + 1, len(edges)):
            c, d = edges[j]
            if c[0] > b[0]:
                break  # sorted by left end: no later edge reaches back
            if min(c[1], d[1]) > max(a[1], b[1]) or max(c[1], d[1]) < min(a[1], b[1]):
                continue
            p = _crossing(a, b, c, d)
            if p is not None and p not in known:
                found.add(p)
    return sorted(found)


def _crossing(a: Cell, b: Cell, c: Cell, d: Cell) -> Cell | None:
    """The cell holding the point where a-b meets c-d, ends included.

    Parallel edges have none: where they overlap, each other's ends are owned
    cells already. The rounding is half up and in integers, so that it names
    the cell the point is in, never its neighbour.
    """
    ux, uy = b[0] - a[0], b[1] - a[1]
    vx, vy = d[0] - c[0], d[1] - c[1]
    wx, wy = c[0] - a[0], c[1] - a[1]
    den = ux * vy - uy * vx
    s = wx * vy - wy * vx
    t = wx * uy - wy * ux
    if den < 0:
        den, s, t = -den, -s, -t
    if den == 0 or s < 0 or s > den or t < 0 or t > den:
        return None
    return (
        a[0] + (2 * s * ux + den) // (2 * den),
        a[1] + (2 * s * uy + den) // (2 * den),
    )
