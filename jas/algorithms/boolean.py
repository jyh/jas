"""Boolean operations on planar polygons (union, intersection, difference, xor).

Port of jas_dioxus/src/algorithms/boolean.rs.

Data model: a `PolygonSet` is a list of rings; a ring is a closed polygon
expressed as a list of (x, y) vertices without the implicit closing vertex.

Carried-rule law: rings alone are geometry, not a region — a `PolyFillRule`
says which points they enclose. `canonicalize(rings, rule)` and the `*_ruled`
entry points consume each operand's declared rule via `boolean_normalize.py`,
producing canonical simple rings whose region is read under the even-odd fill
rule. The four bare entry points (`boolean_union`, `boolean_intersect`,
`boolean_subtract`, `boolean_exclude`) follow the standing convention for bare
sets and read both operands even-odd.
"""

from __future__ import annotations

import math
from dataclasses import dataclass
from enum import Enum
from functools import cmp_to_key

from algorithms.conform import conform

# ---------------------------------------------------------------------------
# Public types
# ---------------------------------------------------------------------------

Point = tuple[float, float]
Ring = list[Point]
PolygonSet = list[Ring]


class PolyFillRule(Enum):
    """Which fill rule reads a `PolygonSet`'s rings (mirrors Rust's
    `PolyFillRule`).
    """

    NONZERO = "nonzero"
    EVENODD = "evenodd"


# ---------------------------------------------------------------------------
# Internal types
# ---------------------------------------------------------------------------


class _Op(Enum):
    UNION = 0
    INTERSECTION = 1
    DIFFERENCE = 2
    XOR = 3


class _Polygon(Enum):
    SUBJECT = 0
    CLIPPING = 1


class _EdgeType(Enum):
    NORMAL = 0
    SAME_TRANSITION = 1
    DIFFERENT_TRANSITION = 2
    NON_CONTRIBUTING = 3


@dataclass
class _SweepEvent:
    point: Point
    is_left: bool
    polygon: _Polygon
    other_event: int = -1
    in_out: bool = False
    other_in_out: bool = False
    in_result: bool = False
    edge_type: _EdgeType = _EdgeType.NORMAL
    prev_in_result: int = -1


# ---------------------------------------------------------------------------
# Public API
# ---------------------------------------------------------------------------


def canonicalize(rings: PolygonSet, rule: PolyFillRule) -> PolygonSet:
    """Consume the carried rule: return canonical simple rings bounding the
    region `rings` denotes under `rule`.
    """
    return _normalize_hook[0](rings, rule)


def boolean_union(a: PolygonSet, b: PolygonSet) -> PolygonSet:
    """`a ∪ b` — region covered by either operand."""
    return _run_boolean(a, b, _Op.UNION)


def boolean_intersect(a: PolygonSet, b: PolygonSet) -> PolygonSet:
    """`a ∩ b` — region covered by both operands."""
    return _run_boolean(a, b, _Op.INTERSECTION)


def boolean_subtract(a: PolygonSet, b: PolygonSet) -> PolygonSet:
    """`a − b` — region in `a` but not `b`. Not symmetric."""
    return _run_boolean(a, b, _Op.DIFFERENCE)


def boolean_exclude(a: PolygonSet, b: PolygonSet) -> PolygonSet:
    """`a ⊕ b` — symmetric difference."""
    return _run_boolean(a, b, _Op.XOR)


def boolean_union_ruled(
    a: PolygonSet, a_rule: PolyFillRule, b: PolygonSet, b_rule: PolyFillRule
) -> PolygonSet:
    """`a ∪ b`, honouring each operand's declared fill rule."""
    return _run_boolean(a, b, _Op.UNION, a_rule, b_rule)


def boolean_intersect_ruled(
    a: PolygonSet, a_rule: PolyFillRule, b: PolygonSet, b_rule: PolyFillRule
) -> PolygonSet:
    """`a ∩ b`, honouring each operand's declared fill rule."""
    return _run_boolean(a, b, _Op.INTERSECTION, a_rule, b_rule)


def boolean_subtract_ruled(
    a: PolygonSet, a_rule: PolyFillRule, b: PolygonSet, b_rule: PolyFillRule
) -> PolygonSet:
    """`a − b`, honouring each operand's declared fill rule."""
    return _run_boolean(a, b, _Op.DIFFERENCE, a_rule, b_rule)


def boolean_exclude_ruled(
    a: PolygonSet, a_rule: PolyFillRule, b: PolygonSet, b_rule: PolyFillRule
) -> PolygonSet:
    """`a ⊕ b`, honouring each operand's declared fill rule."""
    return _run_boolean(a, b, _Op.XOR, a_rule, b_rule)


# ---------------------------------------------------------------------------
# Geometric primitives
# ---------------------------------------------------------------------------


def _point_lex_less(a: Point, b: Point) -> bool:
    if a[0] != b[0]:
        return a[0] < b[0]
    return a[1] < b[1]


def _signed_area(p0: Point, p1: Point, p2: Point) -> float:
    return (p0[0] - p2[0]) * (p1[1] - p2[1]) - (p1[0] - p2[0]) * (p0[1] - p2[1])


# ---------------------------------------------------------------------------
# Event ordering
# ---------------------------------------------------------------------------


def _event_less(events: list[_SweepEvent], a: int, b: int) -> bool:
    ea = events[a]
    eb = events[b]
    if ea.point[0] != eb.point[0]:
        return ea.point[0] < eb.point[0]
    if ea.point[1] != eb.point[1]:
        return ea.point[1] < eb.point[1]
    if ea.is_left != eb.is_left:
        return not ea.is_left  # right before left
    other_a = events[ea.other_event].point
    other_b = events[eb.other_event].point
    area = _signed_area(ea.point, other_a, other_b)
    if area != 0.0:
        return area > 0.0
    return ea.polygon.value < eb.polygon.value


def _status_less(events: list[_SweepEvent], a: int, b: int) -> bool:
    if a == b:
        return False
    ea = events[a]
    eb = events[b]
    other_a = events[ea.other_event].point
    other_b = events[eb.other_event].point
    if (_signed_area(ea.point, other_a, eb.point) != 0.0
            or _signed_area(ea.point, other_a, other_b) != 0.0):
        # Not collinear
        if ea.point == eb.point:
            return _signed_area(ea.point, other_a, other_b) > 0.0
        if _event_less(events, a, b):
            return _signed_area(ea.point, other_a, eb.point) > 0.0
        return _signed_area(eb.point, other_b, ea.point) < 0.0
    # Collinear: tie-break by polygon then by point order
    if ea.polygon != eb.polygon:
        return ea.polygon.value < eb.polygon.value
    if ea.point != eb.point:
        return _point_lex_less(ea.point, eb.point)
    return _point_lex_less(other_a, other_b)


# ---------------------------------------------------------------------------
# Result classification
# ---------------------------------------------------------------------------


def _edge_in_result(event: _SweepEvent, op: _Op) -> bool:
    et = event.edge_type
    if et == _EdgeType.NORMAL:
        if op == _Op.UNION:
            return event.other_in_out
        if op == _Op.INTERSECTION:
            return not event.other_in_out
        if op == _Op.DIFFERENCE:
            if event.polygon == _Polygon.SUBJECT:
                return event.other_in_out
            return not event.other_in_out
        return True  # XOR
    if et == _EdgeType.SAME_TRANSITION:
        return op == _Op.UNION or op == _Op.INTERSECTION
    if et == _EdgeType.DIFFERENT_TRANSITION:
        return op == _Op.DIFFERENCE
    return False  # NON_CONTRIBUTING


# ---------------------------------------------------------------------------
# Snap-rounding
# ---------------------------------------------------------------------------

_SNAP_RATIO = 1e-9


def _snap_grid(a: PolygonSet, b: PolygonSet) -> float | None:
    """Power-of-2 grid spacing as a fraction of the combined bbox diagonal."""
    min_x = math.inf
    min_y = math.inf
    max_x = -math.inf
    max_y = -math.inf
    any_pt = False
    for ring in a:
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
    for ring in b:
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
    dx = max_x - min_x
    dy = max_y - min_y
    diagonal = math.sqrt(dx * dx + dy * dy)
    if diagonal <= 0.0:
        return None
    target = diagonal * _SNAP_RATIO
    if target <= 0.0 or not math.isfinite(target):
        return None
    exponent = math.ceil(math.log2(target))
    return math.ldexp(1.0, exponent)


def _round_half_away_from_zero(v: float) -> float:
    """Round to the nearest integer, ties AWAY from zero. Matches Rust
    ``f64::round`` / Swift ``Double.rounded()`` / OCaml ``Float.round`` — NOT
    Python's built-in ``round`` (banker's, ties-to-even), which would diverge
    from the other three boolean ports on an exact odd-half-integer
    ``x / grid`` and break the cross-app exact-vertex byte gate."""
    return math.floor(v + 0.5) if v >= 0.0 else math.ceil(v - 0.5)


def _snap_round(ps: PolygonSet, grid: float) -> PolygonSet:
    """Snap each vertex to the nearest power-of-2 grid point, dedup, drop
    rings of fewer than 3 distinct vertices."""
    out: PolygonSet = []
    for ring in ps:
        new_ring: Ring = []
        for x, y in ring:
            p: Point = (_round_half_away_from_zero(x / grid) * grid,
                        _round_half_away_from_zero(y / grid) * grid)
            if not new_ring or new_ring[-1] != p:
                new_ring.append(p)
        # Drop wrap-around duplicate
        while len(new_ring) >= 2 and new_ring[0] == new_ring[-1]:
            new_ring.pop()
        if len(new_ring) >= 3:
            out.append(new_ring)
    return out


# How far apart, in grid steps on each axis, two points of a result ring may
# be and still be one corner. See `_drop_neighbouring_points`.
_NEIGHBOUR_STEPS = 4.0


def _drop_neighbouring_points(ps: PolygonSet, grid: float) -> PolygonSet:
    """Drop every point that is within `_NEIGHBOUR_STEPS` grid steps, on both
    axes, of the point kept before it in its ring; the wrap is judged too,
    keeping the first point. Rings left with fewer than three points go.

    Such points are one corner. Where two edges meet only up to rounding (two
    turned shapes on one base line) the corner comes out of conforming twice:
    as a vertex in one cell and as the edges' crossing in a cell nearby. The
    crossing's error grows as the corner narrows (a step at a right angle,
    two at 30 degrees), so four steps covers corners down to about 15
    degrees. The comparison is with the point KEPT, so a run of close points
    thins out rather than collapsing. No point moves, and an edge moves by
    at most four steps: under 1e-8 of the drawing's diagonal. Mirrors Rust's
    ``drop_neighbouring_points`` and Swift's ``dropNeighbouringPoints``.
    """
    reach = grid * _NEIGHBOUR_STEPS

    def near(p: Point, q: Point) -> bool:
        return abs(p[0] - q[0]) <= reach and abs(p[1] - q[1]) <= reach

    out: PolygonSet = []
    for ring in ps:
        kept: Ring = []
        for p in ring:
            if not kept or not near(p, kept[-1]):
                kept.append(p)
        while len(kept) >= 2 and near(kept[-1], kept[0]):
            kept.pop()
        if len(kept) >= 3:
            out.append(kept)
    return out


def _clone_nondegenerate(ps: PolygonSet) -> PolygonSet:
    return [list(r) for r in ps if len(r) >= 3]


# ---------------------------------------------------------------------------
# Sweep state
# ---------------------------------------------------------------------------


def _add_edge(events: list[_SweepEvent], p1: Point, p2: Point, polygon: _Polygon) -> None:
    if p1 == p2:
        return
    if _point_lex_less(p1, p2):
        lp, rp = p1, p2
    else:
        lp, rp = p2, p1
    l = len(events)
    r = l + 1
    le = _SweepEvent(point=lp, is_left=True, polygon=polygon, other_event=r)
    re = _SweepEvent(point=rp, is_left=False, polygon=polygon, other_event=l)
    events.append(le)
    events.append(re)


def _add_polygon_set(events: list[_SweepEvent], ps: PolygonSet, polygon: _Polygon) -> None:
    """Add the edges that bound `ps`, read even-odd.

    An edge the set holds an even number of times has the same side of the
    region on both sides and bounds nothing: two rings that share an edge are
    one region across it. `ps` must be conformed, so that a shared edge is the
    same two vertices in every ring that has it.
    """
    held: dict[tuple[Point, Point], list] = {}
    for ring in ps:
        n = len(ring)
        if n < 3:
            continue
        for i in range(n):
            p, q = ring[i], ring[(i + 1) % n]
            entry = held.setdefault((p, q) if _point_lex_less(p, q) else (q, p), [p, q, 0])
            entry[2] += 1
    for p, q, times in held.values():
        if times % 2 == 1:
            _add_edge(events, p, q, polygon)


# ---------------------------------------------------------------------------
# Top-level dispatch
# ---------------------------------------------------------------------------

# Hook for the normalizer. Set by boolean_normalize.py at import time so we
# avoid a circular import (boolean_normalize imports from this module).
_normalize_hook: list = [lambda ps, rule: ps]


def _set_normalize_hook(fn) -> None:
    _normalize_hook[0] = fn


def _run_boolean(
    a: PolygonSet,
    b: PolygonSet,
    op: _Op,
    a_rule: PolyFillRule = PolyFillRule.EVENODD,
    b_rule: PolyFillRule = PolyFillRule.EVENODD,
) -> PolygonSet:
    # No grid means every point of both operands is one point, or there is
    # none: neither bounds a region.
    grid = _snap_grid(a, b)
    if grid is None:
        return []

    # The operand is conformed to ITSELF before it is normalized: snapping
    # bends slanted edges off each other by more than the normalizer's
    # tolerances.
    def canonical(ps: PolygonSet, rule: PolyFillRule) -> PolygonSet:
        return _normalize_hook[0](conform([_snap_round(ps, grid)], grid)[0], rule)

    result = _run_boolean_sweep(canonical(a, a_rule), canonical(b, b_rule), grid, op)
    return _drop_neighbouring_points(result, grid)


def _run_boolean_sweep(a: PolygonSet, b: PolygonSet, grid: float, op: _Op) -> PolygonSet:
    """Run just the Martinez sweep on inputs whose vertices are multiples of
    `grid`. Conforms the operands to each other.

    It always ends: conformed edges meet only at shared vertices, so the sweep
    never splits one. The events are all known before it starts, and it visits
    each of them once.
    """
    a_empty = all(len(r) < 3 for r in a)
    b_empty = all(len(r) < 3 for r in b)
    if a_empty and b_empty:
        return []
    if a_empty:
        if op in (_Op.UNION, _Op.XOR):
            return _clone_nondegenerate(b)
        return []
    if b_empty:
        if op in (_Op.UNION, _Op.XOR, _Op.DIFFERENCE):
            return _clone_nondegenerate(a)
        return []

    events: list[_SweepEvent] = []
    a_conformed, b_conformed = conform([a, b], grid)
    _add_polygon_set(events, a_conformed, _Polygon.SUBJECT)
    _add_polygon_set(events, b_conformed, _Polygon.CLIPPING)

    # Ascending event_less order so popping from the front is correct.
    def cmp_events(a: int, b: int) -> int:
        if _event_less(events, a, b):
            return -1
        if _event_less(events, b, a):
            return 1
        return 0

    queue: list[int] = list(range(len(events)))
    queue.sort(key=cmp_to_key(cmp_events))

    status: list[int] = []
    for idx in queue:
        ev = events[idx]
        if ev.is_left:
            pos = _status_insert_pos(events, status, idx)
            status.insert(pos, idx)
            # Before the shared-edge check, which compares the in/out flags
            # of the two copies.
            _compute_fields(events, status, pos)
            # An edge both operands have is two entries, side by side: the
            # subject's comes first in the queue and lies below in the status
            # line.
            if pos > 0:
                _classify_shared_edge(events, status[pos - 1], idx, op)
            events[idx].in_result = _edge_in_result(events[idx], op)
        else:
            other = ev.other_event
            if other in status:
                status.remove(other)
            events[idx].in_result = events[other].in_result

    return _connect_edges(events, queue)


# ---------------------------------------------------------------------------
# Status helpers
# ---------------------------------------------------------------------------


def _status_insert_pos(events: list[_SweepEvent], status: list[int], idx: int) -> int:
    lo = 0
    hi = len(status)
    while lo < hi:
        mid = (lo + hi) // 2
        if _status_less(events, status[mid], idx):
            lo = mid + 1
        else:
            hi = mid
    return lo


# ---------------------------------------------------------------------------
# Edges both operands have
# ---------------------------------------------------------------------------


def _classify_shared_edge(events: list[_SweepEvent], e1: int, e2: int, op: _Op) -> None:
    """If `e1` and `e2` are the same edge, one from each operand, classify the
    pair: `e1` as NON_CONTRIBUTING, and `e2` as SAME_TRANSITION (both operands
    lie on the same side of it) or DIFFERENT_TRANSITION (on opposite sides).
    The connection step then emits the edge once, or not at all.

    This is the only way two conformed edges can overlap, so equality of the
    end points is the whole test.
    """
    p, q = events[e1], events[e2]
    if p.polygon == q.polygon or p.point != q.point:
        return
    if events[p.other_event].point != events[q.other_event].point:
        return
    p.edge_type = _EdgeType.NON_CONTRIBUTING
    q.edge_type = (
        _EdgeType.SAME_TRANSITION if p.in_out == q.in_out else _EdgeType.DIFFERENT_TRANSITION
    )
    p.in_result = _edge_in_result(p, op)
    q.in_result = _edge_in_result(q, op)


# ---------------------------------------------------------------------------
# Field computation
# ---------------------------------------------------------------------------


def _compute_fields(events: list[_SweepEvent], status: list[int], pos: int) -> None:
    idx = status[pos]
    ev = events[idx]
    if pos == 0:
        ev.in_out = False
        ev.other_in_out = True
        return
    prev_idx = status[pos - 1]
    prev = events[prev_idx]
    if ev.polygon == prev.polygon:
        ev.in_out = not prev.in_out
        ev.other_in_out = prev.other_in_out
    else:
        prev_other = events[prev.other_event]
        prev_vertical = prev.point[0] == prev_other.point[0]
        ev.in_out = not prev.other_in_out
        ev.other_in_out = (not prev.in_out) if prev_vertical else prev.in_out
    if prev.in_result:
        ev.prev_in_result = prev_idx
    else:
        ev.prev_in_result = prev.prev_in_result


# ---------------------------------------------------------------------------
# Connection step
# ---------------------------------------------------------------------------


def _connect_edges(events: list[_SweepEvent], order: list[int]) -> PolygonSet:
    in_result: list[int] = []
    for idx in order:
        e = events[idx]
        is_in = e.in_result if e.is_left else events[e.other_event].in_result
        if is_in:
            in_result.append(idx)

    pos_in_result: dict[int, int] = {idx: i for i, idx in enumerate(in_result)}
    visited = [False] * len(in_result)
    result: PolygonSet = []

    for start in range(len(in_result)):
        if visited[start]:
            continue
        ring: Ring = []
        i = start
        while True:
            visited[i] = True
            cur_event = in_result[i]
            ring.append(events[cur_event].point)
            partner = events[cur_event].other_event
            partner_pos = pos_in_result.get(partner)
            if partner_pos is None:
                break
            visited[partner_pos] = True
            partner_point = events[partner].point
            nxt: int | None = None
            j = partner_pos + 1
            while j < len(in_result):
                if not visited[j]:
                    if events[in_result[j]].point == partner_point:
                        nxt = j
                        break
                    if events[in_result[j]].point[0] > partner_point[0]:
                        break
                j += 1
            if nxt is None:
                k = partner_pos
                while k > 0:
                    k -= 1
                    if not visited[k]:
                        if events[in_result[k]].point == partner_point:
                            nxt = k
                            break
                        if events[in_result[k]].point[0] < partner_point[0]:
                            break
            if nxt is None:
                break
            i = nxt
            if i == start:
                break
        if len(ring) >= 3:
            result.append(ring)

    # Split any ring that revisits a vertex: the walk above cannot tell which
    # of two regions touching at a pinch vertex it is on, so it emits one
    # self-touching ring where the answer is separate simple rings.
    return _split_pinched_rings(result)


def _first_repeated_vertex(
    ring: list[tuple[float, float]]
) -> tuple[int, int] | None:
    """First repeated vertex ``(i, j)`` with ``i < j`` and ``ring[i] == ring[j]``,
    scanning ``j`` ascending then ``i`` ascending (so ``-0.0 == 0.0`` and
    ``NaN != NaN``). Mirrors Rust's ``first_repeated_vertex`` in
    ``jas_dioxus/src/algorithms/boolean.rs``."""
    seen: dict[tuple[float, float], int] = {}
    for j, (x, y) in enumerate(ring):
        if math.isnan(x) or math.isnan(y):
            continue
        key = (x + 0.0, y + 0.0)
        i = seen.get(key)
        if i is not None:
            return (i, j)
        seen[key] = j
    return None


def _split_pinched_ring(
    ring: list[tuple[float, float]], out: list[list[tuple[float, float]]]
) -> None:
    if len(ring) < 3:
        return
    repeat = _first_repeated_vertex(ring)
    if repeat is None:
        out.append(ring)
        return
    i, j = repeat
    lobe = ring[i:j]
    rest = ring[:i] + ring[j:]
    _split_pinched_ring(lobe, out)
    _split_pinched_ring(rest, out)


def _split_pinched_rings(
    rings: list[list[tuple[float, float]]]
) -> list[list[tuple[float, float]]]:
    """Cut every ring that revisits a vertex into separate simple rings,
    lobe before remainder. Mirrors Rust's ``split_pinched_rings`` in
    ``jas_dioxus/src/algorithms/boolean.rs``."""
    out: list[list[tuple[float, float]]] = []
    for ring in rings:
        _split_pinched_ring(ring, out)
    return out


# Wire the normalizer into _normalize_hook by importing the module after
# all top-level definitions in this file are in place. This avoids the
# circular import: boolean_normalize.py imports from this module.
from algorithms import boolean_normalize as _bn  # noqa: F401, E402
