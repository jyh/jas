"""Ring normalizer: turn an arbitrary (possibly self-intersecting) polygon set
into the canonical set of simple rings that bounds the same region — reading
the input under the fill rule it carries.

Port of jas_dioxus/src/algorithms/boolean_normalize.rs.
"""

from __future__ import annotations

import math
from dataclasses import dataclass

from algorithms.arrangement import (
    VERT_EPS,
    add_or_find_vertex,
    dist,
    split_points,
)
from algorithms.boolean import (
    Point,
    PolyFillRule,
    PolygonSet,
    Ring,
    _set_normalize_hook,
)


def _filled(w: int, rule: PolyFillRule) -> bool:
    """Is a point with winding number `w` inside the region under `rule`?"""
    if rule == PolyFillRule.NONZERO:
        return w != 0
    return w % 2 != 0


def normalize(input_ps: PolygonSet, rule: PolyFillRule) -> PolygonSet:
    """Normalize a polygon set read under `rule`: return the canonical simple
    rings bounding the same region.

    `rule` is mandatory by design (the carried-rule contract).
    """
    if rule == PolyFillRule.EVENODD:
        out: PolygonSet = []
        for ring in input_ps:
            out.extend(_normalize_ring(ring, rule))
        return out
    cleaned: PolygonSet = [
        r for r in (_dedup_consecutive(ring) for ring in input_ps) if len(r) >= 3
    ]
    if not cleaned:
        return []
    if _is_already_normalized(cleaned, rule):
        return cleaned
    return _rebuild_from_arrangement(cleaned, rule)


def _normalize_ring(ring: Ring, rule: PolyFillRule) -> list[Ring]:
    """Normalize a single ring. Returns 0, 1, or more simple rings."""
    cleaned = _dedup_consecutive(ring)
    if len(cleaned) < 3:
        return []
    one: PolygonSet = [cleaned]
    if _is_already_normalized(one, rule):
        return one
    return _rebuild_from_arrangement(one, rule)


# ---------------------------------------------------------------------------
# Vertex cleanup
# ---------------------------------------------------------------------------


def _dedup_consecutive(ring: Ring) -> Ring:
    """Remove consecutive duplicate vertices, including the wrap-around
    duplicate if the ring closes back onto itself.
    """
    out: Ring = []
    for p in ring:
        if not out or out[-1] != p:
            out.append(p)
    while len(out) >= 2 and out[0] == out[-1]:
        out.pop()
    return out


# ---------------------------------------------------------------------------
# Fast path: is the input already a well-formed polygon set?
# ---------------------------------------------------------------------------


@dataclass
class _TaggedEdge:
    a: Point
    b: Point
    ring: int
    edge: int
    ring_len: int


def _tagged_edges(rings: PolygonSet) -> list[_TaggedEdge]:
    out: list[_TaggedEdge] = []
    for ri, ring in enumerate(rings):
        n = len(ring)
        for i in range(n):
            out.append(
                _TaggedEdge(
                    a=ring[i],
                    b=ring[(i + 1) % n],
                    ring=ri,
                    edge=i,
                    ring_len=n,
                )
            )
    return out


def _is_already_normalized(rings: PolygonSet, rule: PolyFillRule) -> bool:
    """True if `rings` already satisfies the normalizer's output contract under
    `rule`, so it can be returned untouched.
    """
    edges = _tagged_edges(rings)
    for e in edges:
        if dist(e.a, e.b) <= VERT_EPS:
            return False
    for i in range(len(edges)):
        for j in range(i + 1, len(edges)):
            p = edges[i]
            q = edges[j]
            pts = split_points(p.a, p.b, q.a, q.b)
            if not pts:
                continue
            same_ring = p.ring == q.ring
            n = p.ring_len
            consecutive = same_ring and (
                (q.edge + 1) % n == p.edge or (p.edge + 1) % n == q.edge
            )
            shared_vertex_only = (
                consecutive
                and len(pts) == 1
                and (pts[0][1] == 0.0 or pts[0][1] == 1.0)
                and (pts[0][2] == 0.0 or pts[0][2] == 1.0)
            )
            if not shared_vertex_only:
                return False
    for ring in rings:
        inside = _sample_inside_simple_ring(ring)
        w_all = _winding_of_set(rings, inside)
        w_self = _winding_number(ring, inside)
        w_without = w_all - w_self
        if _filled(w_all, rule) == _filled(w_without, rule):
            return False
    return True


# ---------------------------------------------------------------------------
# Arrangement path
# ---------------------------------------------------------------------------


def _rebuild_from_arrangement(rings: PolygonSet, rule: PolyFillRule) -> PolygonSet:
    """Rebuild the boundary of the region `rings` denotes under `rule` from a
    conforming arrangement of their edges.
    """
    # ----- 1. Conforming arrangement -----
    segments: list[tuple[Point, Point]] = []
    for ring in rings:
        n = len(ring)
        for i in range(n):
            a = ring[i]
            b = ring[(i + 1) % n]
            if dist(a, b) > VERT_EPS:
                segments.append((a, b))
    if not segments:
        return []

    vert_pts: list[Point] = []
    seg_params: list[list[tuple[float, int]]] = [[] for _ in range(len(segments))]
    for si, (a, b) in enumerate(segments):
        va = add_or_find_vertex(vert_pts, a)
        vb = add_or_find_vertex(vert_pts, b)
        seg_params[si].append((0.0, va))
        seg_params[si].append((1.0, vb))
    for i in range(len(segments)):
        for j in range(i + 1, len(segments)):
            a1, a2 = segments[i]
            b1, b2 = segments[j]
            for p, s, t in split_points(a1, a2, b1, b2):
                v = add_or_find_vertex(vert_pts, p)
                seg_params[i].append((s, v))
                seg_params[j].append((t, v))

    # ----- 2. Undirected atomic spans -----
    span_set: set[tuple[int, int]] = set()
    for params in seg_params:
        params.sort(key=lambda item: item[0])
        chain: list[int] = []
        for _, v in params:
            if not chain or chain[-1] != v:
                chain.append(v)
        for k in range(len(chain) - 1):
            u, v = chain[k], chain[k + 1]
            if u != v:
                span_set.add((u, v) if u < v else (v, u))
    spans = sorted(span_set)
    if not spans:
        return []

    # ----- 3. Winding classification -----
    kept: list[tuple[int, int]] = []
    for si, (u, v) in enumerate(spans):
        ax, ay = vert_pts[u]
        bx, by = vert_pts[v]
        mx = (ax + bx) / 2.0
        my = (ay + by) / 2.0
        dx = bx - ax
        dy = by - ay
        length = math.sqrt(dx * dx + dy * dy)
        if length <= VERT_EPS:
            continue
        nearest = math.inf
        for sj, (p, q) in enumerate(spans):
            if sj == si:
                continue
            d = _point_segment_distance((mx, my), vert_pts[p], vert_pts[q])
            if d < nearest:
                nearest = d
        limit = (
            nearest
            if (math.isfinite(nearest) and nearest > 0.0 and nearest < length)
            else length
        )
        offset = 0.25 * limit
        # Unit left normal of u -> v.
        nx = -dy / length
        ny = dx / length
        w_left = _winding_of_set(rings, (mx + nx * offset, my + ny * offset))
        w_right = _winding_of_set(rings, (mx - nx * offset, my - ny * offset))
        left_filled = _filled(w_left, rule)
        right_filled = _filled(w_right, rule)
        if left_filled == right_filled:
            continue
        if left_filled:
            kept.append((u, v))
        else:
            kept.append((v, u))
    if not kept:
        return []

    # ----- 4. Chain into rings -----
    outgoing: list[list[int]] = [[] for _ in range(len(vert_pts))]
    for ki, (u, _) in enumerate(kept):
        outgoing[u].append(ki)

    def angle_of(ki: int) -> float:
        u, v = kept[ki]
        ax, ay = vert_pts[u]
        bx, by = vert_pts[v]
        return math.atan2(by - ay, bx - ax)

    for lst in outgoing:
        lst.sort(key=angle_of)

    used = [False] * len(kept)
    out: PolygonSet = []
    for start in range(len(kept)):
        if used[start]:
            continue
        ring: Ring = []
        e = start
        while True:
            used[e] = True
            ring.append(vert_pts[kept[e][0]])
            v = kept[e][1]
            ox, oy = vert_pts[kept[e][0]]
            vx, vy = vert_pts[v]
            back = math.atan2(oy - vy, ox - vx)
            lst = outgoing[v]
            if not lst:
                break
            pick = lst[-1]
            for cand in lst:
                if angle_of(cand) < back:
                    pick = cand
                else:
                    break
            if pick == start:
                break
            if used[pick]:
                break
            e = pick
        ring = _dedup_consecutive(ring)
        if len(ring) >= 3:
            out.append(ring)
    return out


# ---------------------------------------------------------------------------
# Winding and sampling
# ---------------------------------------------------------------------------


def _winding_number(ring: Ring, point: Point) -> int:
    n = len(ring)
    if n < 3:
        return 0
    px, py = point
    w = 0
    for i in range(n):
        x1, y1 = ring[i]
        x2, y2 = ring[(i + 1) % n]
        upward = y1 <= py and y2 > py
        downward = y2 <= py and y1 > py
        if not upward and not downward:
            continue
        t = (py - y1) / (y2 - y1)
        x_cross = x1 + t * (x2 - x1)
        if x_cross > px:
            if upward:
                w += 1
            else:
                w -= 1
    return w


def _winding_of_set(rings: PolygonSet, point: Point) -> int:
    return sum(_winding_number(r, point) for r in rings)


def _point_segment_distance(p: Point, a: Point, b: Point) -> float:
    dx = b[0] - a[0]
    dy = b[1] - a[1]
    len2 = dx * dx + dy * dy
    if len2 <= 0.0:
        return dist(p, a)
    t = ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2
    if t < 0.0:
        t = 0.0
    elif t > 1.0:
        t = 1.0
    return dist(p, (a[0] + t * dx, a[1] + t * dy))


def _sample_inside_simple_ring(ring: Ring) -> Point:
    assert len(ring) >= 3
    x0, y0 = ring[0]
    x1, y1 = ring[1]
    mx = (x0 + x1) / 2.0
    my = (y0 + y1) / 2.0
    dx = x1 - x0
    dy = y1 - y0
    length = math.sqrt(dx * dx + dy * dy)
    if length == 0.0:
        x2, y2 = ring[2]
        return ((x0 + x1 + x2) / 3.0, (y0 + y1 + y2) / 3.0)
    nx = -dy / length
    ny = dx / length
    offset = length * 1e-4
    left: Point = (mx + nx * offset, my + ny * offset)
    right: Point = (mx - nx * offset, my - ny * offset)
    return left if _winding_number(ring, left) != 0 else right


# Wire normalize into boolean's hook so _run_boolean uses it.
_set_normalize_hook(normalize)
