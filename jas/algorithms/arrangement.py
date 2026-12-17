"""Shared arrangement primitives: the segment-splitting predicate and
epsilon policy.

Port of jas_dioxus/src/algorithms/arrangement.rs.
"""

from __future__ import annotations

import math

Point = tuple[float, float]

# Vertex coincidence and zero-length tolerance, in input units.
VERT_EPS: float = 1e-9

# Parameter-band epsilon: |s| <= PARAM_EPS means "at the start".
PARAM_EPS: float = 1e-9

# Determinant tolerance for parallel-pair detection.
DENOM_EPS: float = 1e-12

# Perpendicular-distance tolerance for collinearity of a parallel pair,
# in input units.
COLLINEAR_EPS: float = 1e-9


def dist(a: Point, b: Point) -> float:
    """Euclidean distance."""
    dx = a[0] - b[0]
    dy = a[1] - b[1]
    return math.sqrt(dx * dx + dy * dy)


def add_or_find_vertex(verts: list[Point], pt: Point) -> int:
    """Linear-search vertex dedup: return the index of an existing vertex
    within `VERT_EPS` of `pt`, or append `pt` and return its index.
    """
    for i, v in enumerate(verts):
        if dist(v, pt) < VERT_EPS:
            return i
    verts.append(pt)
    return len(verts) - 1


def _clamp01(v: float) -> float:
    if v < 0.0:
        return 0.0
    if v > 1.0:
        return 1.0
    return v


def _line_distance(a1: Point, a2: Point, p: Point) -> float:
    """Perpendicular distance from `p` to the infinite line through `a1`, `a2`.
    Returns the distance to `a1` for a degenerate segment.
    """
    dx = a2[0] - a1[0]
    dy = a2[1] - a1[1]
    length = math.sqrt(dx * dx + dy * dy)
    if length <= VERT_EPS:
        return dist(a1, p)
    return abs((p[0] - a1[0]) * dy - (p[1] - a1[1]) * dx) / length


def _on_one_line(a1: Point, a2: Point, b1: Point, b2: Point) -> bool:
    """Are the two segments on one line: both ends of either within
    `COLLINEAR_EPS` of the line through the other?

    Asked before the determinant is believed. `DENOM_EPS` is absolute and a
    determinant grows with the product of the lengths, so for a slanted
    collinear pair it is rounding, often over the threshold, and the
    parameters divided by it are rounding over rounding.
    """
    return (
        _line_distance(a1, a2, b1) <= COLLINEAR_EPS
        and _line_distance(a1, a2, b2) <= COLLINEAR_EPS
    ) or (
        _line_distance(b1, b2, a1) <= COLLINEAR_EPS
        and _line_distance(b1, b2, a2) <= COLLINEAR_EPS
    )


def _project_param(a1: Point, a2: Point, p: Point) -> float:
    """Parameter of `p` projected onto segment `a1`-`a2`, clamped to `[0, 1]`.
    Returns 0 for a degenerate segment.
    """
    dx = a2[0] - a1[0]
    dy = a2[1] - a1[1]
    len2 = dx * dx + dy * dy
    if len2 <= 0.0:
        return 0.0
    return _clamp01(((p[0] - a1[0]) * dx + (p[1] - a1[1]) * dy) / len2)


def _snap_param(v: float) -> float:
    """Snap a parameter within `PARAM_EPS` of an endpoint onto that endpoint."""
    if v <= PARAM_EPS:
        return 0.0
    if v >= 1.0 - PARAM_EPS:
        return 1.0
    return v


def split_points(
    a1: Point, a2: Point, b1: Point, b2: Point
) -> list[tuple[Point, float, float]]:
    """Every arrangement-relevant meeting point of segments `a1`-`a2` and
    `b1`-`b2`, as `(point, s, t)` where `s` is the parameter on `a` and `t`
    its parameter on `b`.

    Reports proper crossings, T-junctions, endpoint coincidences, and
    collinear-overlap ends. Whenever a parameter sits at an endpoint, the
    returned point is that exact endpoint rather than a recomputed value.
    """
    dxa = a2[0] - a1[0]
    dya = a2[1] - a1[1]
    dxb = b2[0] - b1[0]
    dyb = b2[1] - b1[1]
    denom = dxa * dyb - dya * dxb

    one_line = _on_one_line(a1, a2, b1, b2)
    if not one_line:
        # Two segments off each other's line meet at most once, so a shared end
        # IS the meeting. Computed instead, at a grazing angle it lands beside
        # the vertex.
        for p, s, q, t in (
            (a1, 0.0, b1, 0.0),
            (a1, 0.0, b2, 1.0),
            (a2, 1.0, b1, 0.0),
            (a2, 1.0, b2, 1.0),
        ):
            if p == q:
                return [(p, s, t)]

    if abs(denom) > DENOM_EPS and not one_line:
        dxab = a1[0] - b1[0]
        dyab = a1[1] - b1[1]
        s = (dxb * dyab - dyb * dxab) / denom
        t = (dxa * dyab - dya * dxab) / denom
        if (
            s < -PARAM_EPS
            or s > 1.0 + PARAM_EPS
            or t < -PARAM_EPS
            or t > 1.0 + PARAM_EPS
        ):
            return []
        s = _snap_param(s)
        t = _snap_param(t)
        if s == 0.0:
            p = a1
        elif s == 1.0:
            p = a2
        elif t == 0.0:
            p = b1
        elif t == 1.0:
            p = b2
        else:
            p = (a1[0] + s * dxa, a1[1] + s * dya)
        return [(p, s, t)]

    # Parallel. Only collinear pairs can overlap.
    len2a = dxa * dxa + dya * dya
    if len2a <= 0.0:
        return []
    if not one_line:
        return []

    # Project b's endpoints into a's parameter space (unclamped).
    tb1 = ((b1[0] - a1[0]) * dxa + (b1[1] - a1[1]) * dya) / len2a
    tb2 = ((b2[0] - a1[0]) * dxa + (b2[1] - a1[1]) * dya) / len2a
    if tb1 <= tb2:
        lo, hi = tb1, tb2
    else:
        lo, hi = tb2, tb1
    start = lo if lo > 0.0 else 0.0
    end = hi if hi < 1.0 else 1.0
    if end < start - PARAM_EPS:
        return []

    out: list[tuple[Point, float, float]] = []
    ends = [start] if abs(end - start) <= PARAM_EPS else [start, end]
    for u in ends:
        s = _snap_param(u)
        # Pick the original endpoint exactly rather than re-deriving it.
        if s == 0.0:
            p = a1
        elif s == 1.0:
            p = a2
        elif abs(u - tb1) <= PARAM_EPS:
            p = b1
        elif abs(u - tb2) <= PARAM_EPS:
            p = b2
        else:
            p = (a1[0] + u * dxa, a1[1] + u * dya)
        t = _snap_param(_project_param(b1, b2, p))
        out.append((p, s, t))
    return out
