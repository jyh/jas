"""Path-level operations: anchor insertion / deletion, eraser
split, cubic/quad evaluation + projection.

Python analogue of jas_dioxus/src/geometry/path_ops.rs,
JasSwift/Sources/Geometry/PathOps.swift, and
jas_ocaml/lib/geometry/path_ops.ml.

L2 primitives per NATIVE_BOUNDARY.md §5 — path geometry is shared
across vector-illustration apps.
"""

from __future__ import annotations

import math
from dataclasses import dataclass

from geometry.element import (
    FLATTEN_STEPS,
    ArcTo,
    ClosePath,
    CurveTo,
    LineTo,
    MoveTo,
    PathCommand,
    QuadTo,
    SmoothCurveTo,
    SmoothQuadTo,
)

# ── Basic helpers ────────────────────────────────────────


def lerp(a: float, b: float, t: float) -> float:
    """Linear interpolation."""
    return a + t * (b - a)


def eval_cubic(
    x0: float, y0: float,
    x1: float, y1: float,
    x2: float, y2: float,
    x3: float, y3: float,
    t: float,
) -> tuple[float, float]:
    """Evaluate a cubic Bezier at parameter t."""
    mt = 1.0 - t
    x = (mt ** 3) * x0 + 3 * (mt ** 2) * t * x1 \
        + 3 * mt * (t ** 2) * x2 + (t ** 3) * x3
    y = (mt ** 3) * y0 + 3 * (mt ** 2) * t * y1 \
        + 3 * mt * (t ** 2) * y2 + (t ** 3) * y3
    return (x, y)


def eval_quad(
    x0: float, y0: float,
    x1: float, y1: float,
    x2: float, y2: float,
    t: float,
) -> tuple[float, float]:
    """Evaluate a quadratic Bezier at parameter t."""
    mt = 1.0 - t
    x = (mt * mt) * x0 + 2.0 * mt * t * x1 + (t * t) * x2
    y = (mt * mt) * y0 + 2.0 * mt * t * y1 + (t * t) * y2
    return (x, y)


def cmd_endpoint(cmd: PathCommand) -> tuple[float, float] | None:
    """Endpoint of a path command (``None`` for ``ClosePath``)."""
    if isinstance(cmd, (MoveTo, LineTo)):
        return (cmd.x, cmd.y)
    if isinstance(cmd, CurveTo):
        return (cmd.x, cmd.y)
    if isinstance(cmd, QuadTo):
        return (cmd.x, cmd.y)
    if isinstance(cmd, SmoothCurveTo):
        return (cmd.x, cmd.y)
    if isinstance(cmd, SmoothQuadTo):
        return (cmd.x, cmd.y)
    if isinstance(cmd, ArcTo):
        return (cmd.x, cmd.y)
    return None


def cmd_start_points(cmds: tuple[PathCommand, ...] | list) -> list[tuple[float, float]]:
    """Build a parallel list of "pen position before each command."""
    starts: list[tuple[float, float]] = []
    cur = (0.0, 0.0)
    for cmd in cmds:
        starts.append(cur)
        ep = cmd_endpoint(cmd)
        if ep is not None:
            cur = ep
    return starts


def cmd_start_point(cmds, cmd_idx: int) -> tuple[float, float]:
    """Start point of command at ``cmd_idx``. ``(0, 0)`` when
    ``cmd_idx == 0`` or the prior command has no endpoint."""
    if cmd_idx <= 0:
        return (0.0, 0.0)
    prev = cmds[cmd_idx - 1]
    ep = cmd_endpoint(prev)
    return ep if ep is not None else (0.0, 0.0)


# ── A path as it is opened: lines and curves that say all they are ──


def plain_segments(commands) -> tuple[PathCommand, ...]:
    """The same path with no command that leans on the one before it: a curve
    that carries on from the last (``S``, ``T``) with its first handle written
    out, and an arc (``A``) as one cubic for each quarter turn, or part of one.

    Every way into a document reads its paths through this (the SVG reader, and
    the reader of work saved inside the app), so what draws, selects, dashes,
    cuts or prints a path never meets one of the three. Mirrors Rust
    ``plain_segments``."""
    out: list[PathCommand] = []
    at = start = (0.0, 0.0)
    # The last handle of the curve just drawn, if that was a cubic, or a
    # quadratic: each carries on from its own kind alone.
    cubic = quad = None
    for cmd in commands:
        from_cubic, from_quad, cubic, quad = cubic, quad, None, None

        def mirrored(h, at=at):
            return at if h is None else (2.0 * at[0] - h[0], 2.0 * at[1] - h[1])

        if isinstance(cmd, SmoothCurveTo):
            cubic = (cmd.x2, cmd.y2)
            out.append(CurveTo(*mirrored(from_cubic), cmd.x2, cmd.y2, cmd.x, cmd.y))
        elif isinstance(cmd, SmoothQuadTo):
            quad = mirrored(from_quad)
            out.append(QuadTo(*quad, cmd.x, cmd.y))
        elif isinstance(cmd, ArcTo):
            out.extend(_arc_curves(at, cmd))
        else:
            if isinstance(cmd, CurveTo):
                cubic = (cmd.x2, cmd.y2)
            elif isinstance(cmd, QuadTo):
                quad = (cmd.x1, cmd.y1)
            out.append(cmd)
        at = cmd_endpoint(cmd) or start
        if isinstance(cmd, MoveTo):
            start = at
    return tuple(out)


def _arc_curves(begin: tuple[float, float], arc: ArcTo) -> list[PathCommand]:
    """An arc of an ellipse as cubic curves, one for each quarter turn or part
    of one (SVG 2, implementation notes B.2). Sizes too small to reach from
    ``begin`` to the end are grown until they do; an arc with no size, or that
    ends where it starts, is the line to its end, as a browser draws it. Mirrors
    Rust ``arc_curves``, sum for sum: the two write the same digits."""
    end, line = (arc.x, arc.y), [LineTo(arc.x, arc.y)]
    rx, ry = abs(arc.rx), abs(arc.ry)
    if rx == 0 or ry == 0 or begin == end:
        return line
    sin, cos = math.sin(math.radians(arc.x_rotation)), math.cos(math.radians(arc.x_rotation))
    # Half the way from end to end, where the ellipse is a circle of radius 1
    # that stands level.
    hx, hy = (end[0] - begin[0]) / 2.0, (end[1] - begin[1]) / 2.0
    ux, uy = (cos * hx + sin * hy) / rx, (cos * hy - sin * hx) / ry
    reach = math.sqrt(ux * ux + uy * uy)
    # The short way round so large a circle leaves the line by less than a hair
    # of it, and the sums below would lose that hair and more.
    if not math.isfinite(reach) or reach < (1e-300 if arc.large_arc else 1e-7):
        return line
    # The centre is ``rise`` half-ways off the middle, square to the way. Half a
    # turn is its own case: there the last digit of ``reach``, which is not the
    # same on every computer, would move the centre by its square root. It is
    # also the arc whose sizes are grown: round the middle, through both ends.
    rise, turn = 0.0, math.pi
    if reach <= 1.0 - 1e-12:
        short = 2.0 * math.asin(reach)
        rise = math.sqrt(1.0 - reach * reach) / reach
        turn = 2.0 * math.pi - short if arc.large_arc else short
    if arc.large_arc == arc.sweep:
        rise = -rise
    cx, cy = -rise * uy, rise * ux
    if not arc.sweep:
        turn = -turn
    pieces = max(1, math.ceil(abs(turn) / (math.pi / 2.0) - 1e-6))
    handle = 4.0 / 3.0 * math.tan(turn / pieces / 4.0)
    # The point of that circle ``i`` pieces on from the start, as a direction
    # from the centre, and the place on the page of a point beside it.
    sx, sy = -ux - cx, -uy - cy

    def on(i):
        s, c = math.sin(turn * i / pieces), math.cos(turn * i / pieces)
        return sx * c - sy * s, sx * s + sy * c

    mx, my = (begin[0] + end[0]) / 2.0, (begin[1] + end[1]) / 2.0

    def place(px, py):
        x, y = (cx + px) * rx, (cy + py) * ry
        return mx + cos * x - sin * y, my + sin * x + cos * y

    out: list[PathCommand] = []
    for i in range(pieces):
        (ax, ay), (bx, by) = on(i), on(i + 1)
        last = end if i + 1 == pieces else place(bx, by)
        points = (*place(ax - handle * ay, ay + handle * ax), *place(bx + handle * by, by - handle * bx), *last)
        # Sizes past what a number holds draw nothing anyone could see bend.
        if not all(map(math.isfinite, points)):
            return line
        out.append(CurveTo(*points))
    return out


# ── Flattening ───────────────────────────────────────────


def flatten_with_cmd_map(
    cmds,
) -> tuple[list[tuple[float, float]], list[int]]:
    """Flatten path commands into a polyline with a parallel
    cmd-index map. Mirrors the Rust/Swift/OCaml kernels."""
    steps = FLATTEN_STEPS
    pts: list[tuple[float, float]] = []
    cmap: list[int] = []
    cx = 0.0
    cy = 0.0
    for i, cmd in enumerate(cmds):
        if isinstance(cmd, (MoveTo, LineTo)):
            pts.append((cmd.x, cmd.y))
            cmap.append(i)
            cx, cy = cmd.x, cmd.y
        elif isinstance(cmd, CurveTo):
            for k in range(1, steps + 1):
                t = k / steps
                bx, by = eval_cubic(cx, cy, cmd.x1, cmd.y1,
                                    cmd.x2, cmd.y2, cmd.x, cmd.y, t)
                pts.append((bx, by))
                cmap.append(i)
            cx, cy = cmd.x, cmd.y
        elif isinstance(cmd, QuadTo):
            for k in range(1, steps + 1):
                t = k / steps
                mt = 1.0 - t
                bx = mt * mt * cx + 2 * mt * t * cmd.x1 + t * t * cmd.x
                by = mt * mt * cy + 2 * mt * t * cmd.y1 + t * t * cmd.y
                pts.append((bx, by))
                cmap.append(i)
            cx, cy = cmd.x, cmd.y
        elif isinstance(cmd, ClosePath):
            pass
        else:
            ep = cmd_endpoint(cmd)
            if ep is not None:
                pts.append(ep)
                cmap.append(i)
                cx, cy = ep
    return (pts, cmap)


# ── Projection ───────────────────────────────────────────


def closest_on_line(
    x0: float, y0: float, x1: float, y1: float,
    px: float, py: float,
) -> tuple[float, float]:
    """Closest-point projection onto a line segment.
    Returns ``(distance, t)``."""
    dx = x1 - x0
    dy = y1 - y0
    len_sq = dx * dx + dy * dy
    if len_sq == 0.0:
        d = math.hypot(px - x0, py - y0)
        return (d, 0.0)
    t = ((px - x0) * dx + (py - y0) * dy) / len_sq
    t = max(0.0, min(1.0, t))
    qx = x0 + t * dx
    qy = y0 + t * dy
    return (math.hypot(px - qx, py - qy), t)


def closest_on_cubic(
    x0: float, y0: float,
    x1: float, y1: float,
    x2: float, y2: float,
    x3: float, y3: float,
    px: float, py: float,
) -> tuple[float, float]:
    """Closest-point projection onto a cubic. 50-sample coarse +
    20-iter trisection refinement. Matches the other ports."""
    steps = 50
    best_dist = float("inf")
    best_t = 0.0
    for i in range(steps + 1):
        t = i / steps
        bx, by = eval_cubic(x0, y0, x1, y1, x2, y2, x3, y3, t)
        d = math.hypot(px - bx, py - by)
        if d < best_dist:
            best_dist = d
            best_t = t
    lo = max(best_t - 1.0 / steps, 0.0)
    hi = min(best_t + 1.0 / steps, 1.0)
    for _ in range(20):
        t1 = lo + (hi - lo) / 3.0
        t2 = hi - (hi - lo) / 3.0
        bx1, by1 = eval_cubic(x0, y0, x1, y1, x2, y2, x3, y3, t1)
        bx2, by2 = eval_cubic(x0, y0, x1, y1, x2, y2, x3, y3, t2)
        d1 = math.hypot(px - bx1, py - by1)
        d2 = math.hypot(px - bx2, py - by2)
        if d1 < d2:
            hi = t2
        else:
            lo = t1
    best_t = (lo + hi) / 2.0
    bx, by = eval_cubic(x0, y0, x1, y1, x2, y2, x3, y3, best_t)
    return (math.hypot(px - bx, py - by), best_t)


def closest_on_quad(
    x0: float, y0: float,
    x1: float, y1: float,
    x2: float, y2: float,
    px: float, py: float,
) -> tuple[float, float]:
    """Closest-point projection onto a quadratic Bezier. 50-sample coarse +
    20-iter trisection refinement. Matches the other ports."""
    steps = 50
    best_dist = float("inf")
    best_t = 0.0
    for i in range(steps + 1):
        t = i / steps
        bx, by = eval_quad(x0, y0, x1, y1, x2, y2, t)
        d = math.hypot(px - bx, py - by)
        if d < best_dist:
            best_dist = d
            best_t = t
    lo = max(best_t - 1.0 / steps, 0.0)
    hi = min(best_t + 1.0 / steps, 1.0)
    for _ in range(20):
        t1 = lo + (hi - lo) / 3.0
        t2 = hi - (hi - lo) / 3.0
        bx1, by1 = eval_quad(x0, y0, x1, y1, x2, y2, t1)
        bx2, by2 = eval_quad(x0, y0, x1, y1, x2, y2, t2)
        d1 = math.hypot(px - bx1, py - by1)
        d2 = math.hypot(px - bx2, py - by2)
        if d1 < d2:
            hi = t2
        else:
            lo = t1
    best_t = (lo + hi) / 2.0
    bx, by = eval_quad(x0, y0, x1, y1, x2, y2, best_t)
    return (math.hypot(px - bx, py - by), best_t)


def closest_segment_and_t(
    cmds, px: float, py: float,
) -> tuple[int, float] | None:
    """Find which segment of the path ``(px, py)`` is closest to,
    plus the t-on-that-segment."""
    best_dist = float("inf")
    best_seg = 0
    best_t = 0.0
    cx = 0.0
    cy = 0.0
    sx = 0.0
    sy = 0.0
    for i, cmd in enumerate(cmds):
        if isinstance(cmd, MoveTo):
            cx, cy = cmd.x, cmd.y
            sx, sy = cmd.x, cmd.y
        elif isinstance(cmd, LineTo):
            dist, t = closest_on_line(cx, cy, cmd.x, cmd.y, px, py)
            if dist < best_dist:
                best_dist = dist
                best_seg = i
                best_t = t
            cx, cy = cmd.x, cmd.y
        elif isinstance(cmd, CurveTo):
            dist, t = closest_on_cubic(cx, cy, cmd.x1, cmd.y1,
                                       cmd.x2, cmd.y2, cmd.x, cmd.y, px, py)
            if dist < best_dist:
                best_dist = dist
                best_seg = i
                best_t = t
            cx, cy = cmd.x, cmd.y
        elif isinstance(cmd, QuadTo):
            dist, t = closest_on_quad(cx, cy, cmd.x1, cmd.y1, cmd.x, cmd.y, px, py)
            if dist < best_dist:
                best_dist = dist
                best_seg = i
                best_t = t
            cx, cy = cmd.x, cmd.y
        elif isinstance(cmd, ClosePath):
            if math.hypot(sx - cx, sy - cy) > 1e-12:
                dist, t = closest_on_line(cx, cy, sx, sy, px, py)
                if dist < best_dist:
                    best_dist = dist
                    best_seg = i
                    best_t = t
            cx, cy = sx, sy
        else:
            ep = cmd_endpoint(cmd)
            if ep is not None:
                cx, cy = ep
    if not math.isfinite(best_dist):
        return None
    return (best_seg, best_t)


# ── Splitting ────────────────────────────────────────────


def split_cubic(
    x0: float, y0: float,
    x1: float, y1: float,
    x2: float, y2: float,
    x3: float, y3: float,
    t: float,
) -> tuple[tuple[float, float, float, float, float, float],
           tuple[float, float, float, float, float, float]]:
    """Split a cubic at ``t``. Returns ``(first, second)`` where
    each is a ``(x1, y1, x2, y2, x, y)`` tuple."""
    a1x = lerp(x0, x1, t); a1y = lerp(y0, y1, t)
    a2x = lerp(x1, x2, t); a2y = lerp(y1, y2, t)
    a3x = lerp(x2, x3, t); a3y = lerp(y2, y3, t)
    b1x = lerp(a1x, a2x, t); b1y = lerp(a1y, a2y, t)
    b2x = lerp(a2x, a3x, t); b2y = lerp(a2y, a3y, t)
    mx = lerp(b1x, b2x, t); my = lerp(b1y, b2y, t)
    return (
        (a1x, a1y, b1x, b1y, mx, my),
        (b2x, b2y, a3x, a3y, x3, y3),
    )


def split_cubic_cmd_at(
    p0: tuple[float, float],
    x1: float, y1: float, x2: float, y2: float, x: float, y: float,
    t: float,
) -> tuple[CurveTo, CurveTo]:
    """Split a cubic at ``t``, returning two ``CurveTo`` commands."""
    first, second = split_cubic(p0[0], p0[1], x1, y1, x2, y2, x, y, t)
    return (
        CurveTo(x1=first[0], y1=first[1], x2=first[2], y2=first[3],
                x=first[4], y=first[5]),
        CurveTo(x1=second[0], y1=second[1], x2=second[2], y2=second[3],
                x=second[4], y=second[5]),
    )


def split_quad_cmd_at(
    p0: tuple[float, float],
    qx: float, qy: float, x: float, y: float,
    t: float,
) -> tuple[QuadTo, QuadTo]:
    """Split a quadratic at ``t``, returning two ``QuadTo`` commands."""
    ax = lerp(p0[0], qx, t); ay = lerp(p0[1], qy, t)
    bx = lerp(qx, x, t); by = lerp(qy, y, t)
    cx = lerp(ax, bx, t); cy = lerp(ay, by, t)
    return (
        QuadTo(x1=ax, y1=ay, x=cx, y=cy),
        QuadTo(x1=bx, y1=by, x=x, y=y),
    )


# ── Anchor deletion ──────────────────────────────────────


def _is_anchor_cmd(cmd) -> bool:
    return isinstance(cmd, (MoveTo, LineTo, CurveTo, QuadTo))


def _count_anchors(cmds) -> int:
    return sum(1 for c in cmds if _is_anchor_cmd(c))


def _pen_before(cmds, idx: int) -> tuple[float, float]:
    px, py = 0.0, 0.0
    sx, sy = 0.0, 0.0
    for c in cmds[:idx]:
        if isinstance(c, MoveTo):
            px, py = c.x, c.y
            sx, sy = c.x, c.y
        elif isinstance(c, ClosePath):
            px, py = sx, sy
        else:
            ep = cmd_endpoint(c)
            if ep is not None:
                px, py = ep
    return (px, py)


def _merge_segments(
    prev_pt: tuple[float, float],
    cmd_at,
    cmd_after,
):
    """Merge two adjacent path segment commands preserving outer handles
    (elevating ``QuadTo`` to its equivalent cubic handles)."""
    if isinstance(cmd_at, LineTo) and isinstance(cmd_after, LineTo):
        return LineTo(cmd_after.x, cmd_after.y)
    px, py = prev_pt
    if isinstance(cmd_at, CurveTo):
        c1x, c1y = cmd_at.x1, cmd_at.y1
    elif isinstance(cmd_at, QuadTo):
        c1x = px + (2.0 / 3.0) * (cmd_at.x1 - px)
        c1y = py + (2.0 / 3.0) * (cmd_at.y1 - py)
    else:
        c1x, c1y = px, py
    if isinstance(cmd_after, CurveTo):
        c2x, c2y, ex, ey = cmd_after.x2, cmd_after.y2, cmd_after.x, cmd_after.y
    elif isinstance(cmd_after, QuadTo):
        ex, ey = cmd_after.x, cmd_after.y
        c2x = ex + (2.0 / 3.0) * (cmd_after.x1 - ex)
        c2y = ey + (2.0 / 3.0) * (cmd_after.y1 - ey)
    else:
        c2x, c2y, ex, ey = cmd_after.x, cmd_after.y, cmd_after.x, cmd_after.y
    return CurveTo(x1=c1x, y1=c1y, x2=c2x, y2=c2y, x=ex, y=ey)


def delete_anchor_from_path(cmds, anchor_idx: int):
    """Delete the anchor at ``anchor_idx``. Returns ``None`` if the
    result would have < 2 anchors. A subpath that falls below 2 distinct
    anchors is removed whole (with its ``ClosePath``), leaving other
    subpaths intact. In a closed subpath whose closing segment returns to
    the starting ``MoveTo``, start and closing return count as one anchor
    and deleting either joins the last segment to the first by their outer
    handles."""
    cmds = list(cmds)
    if anchor_idx < 0 or anchor_idx >= len(cmds) or not _is_anchor_cmd(cmds[anchor_idx]):
        return cmds

    # Locate the subpath [s_start, s_end) containing anchor_idx.
    s_start = anchor_idx
    while s_start > 0 and not isinstance(cmds[s_start], MoveTo):
        s_start -= 1
    s_end = anchor_idx + 1
    while s_end < len(cmds) and not isinstance(cmds[s_end], MoveTo):
        s_end += 1

    sub = cmds[s_start:s_end]
    local_idx = anchor_idx - s_start
    sub_anchors = [i for i, c in enumerate(sub) if _is_anchor_cmd(c)]

    # Detect a closed subpath whose final segment returns to its MoveTo start
    # (e.g. pen-closed curve M A, C B, C C, C A, Z).
    has_close = len(sub) > 0 and isinstance(sub[-1], ClosePath)
    closed_return = False
    if (
        has_close
        and len(sub_anchors) >= 2
        and isinstance(sub[0], MoveTo)
        and sub_anchors[-1] == len(sub) - 2
    ):
        last_cmd = sub[sub_anchors[-1]]
        if isinstance(last_cmd, (LineTo, CurveTo, QuadTo)):
            if math.hypot(last_cmd.x - sub[0].x, last_cmd.y - sub[0].y) <= 1e-6:
                closed_return = True

    effective_count = len(sub_anchors) - (1 if closed_return else 0)
    if effective_count <= 2:
        # Subpath falls below 2 anchors: drop this subpath whole (with its Z).
        new_sub: list = []
    elif closed_return and (local_idx == 0 or local_idx == sub_anchors[-1]):
        # Deleting the shared start/return anchor: promote sub[1]'s endpoint
        # to the new MoveTo and join the closing segment into sub[1].
        last_idx = sub_anchors[-1]
        first_seg = sub[1]
        last_seg = sub[last_idx]
        if isinstance(first_seg, (LineTo, CurveTo, QuadTo)):
            prev_pt = _pen_before(sub, last_idx)
            merged_close = _merge_segments(prev_pt, last_seg, first_seg)
            new_sub = (
                [MoveTo(first_seg.x, first_seg.y)]
                + sub[2:last_idx]
                + [merged_close]
                + sub[last_idx + 1:]
            )
        else:
            new_sub = []
    elif local_idx == 0 and isinstance(sub[0], MoveTo):
        if len(sub) > 1 and isinstance(sub[1], (LineTo, CurveTo, QuadTo)):
            new_sub = [MoveTo(sub[1].x, sub[1].y)] + sub[2:]
        else:
            new_sub = []
    elif local_idx == sub_anchors[-1]:
        new_sub = sub[:local_idx] + sub[local_idx + 1:]
    elif local_idx + 1 < len(sub) and isinstance(sub[local_idx + 1], (ClosePath, MoveTo)):
        new_sub = sub[:local_idx] + sub[local_idx + 1:]
    else:
        cmd_at = sub[local_idx]
        cmd_after = sub[local_idx + 1]
        if (
            isinstance(cmd_at, (LineTo, CurveTo, QuadTo))
            and isinstance(cmd_after, (LineTo, CurveTo, QuadTo))
        ):
            merged = _merge_segments(_pen_before(sub, local_idx), cmd_at, cmd_after)
            new_sub = sub[:local_idx] + [merged] + sub[local_idx + 2:]
        else:
            new_sub = sub[:local_idx] + sub[local_idx + 1:]

    result = cmds[:s_start] + new_sub + cmds[s_end:]
    if _count_anchors(result) < 2:
        return None
    return result


# ── Anchor insertion ─────────────────────────────────────


@dataclass
class InsertAnchorResult:
    commands: list
    first_new_idx: int
    anchor_x: float
    anchor_y: float


def insert_point_in_path(cmds, seg_idx: int, t: float) -> InsertAnchorResult:
    """Insert an anchor at parameter ``t`` along the segment at
    ``seg_idx``. Returns the new command list plus the new anchor's
    position."""
    cmds = list(cmds)
    result: list = []
    cx = 0.0
    cy = 0.0
    sx = 0.0
    sy = 0.0
    first_new_idx = 0
    anchor_x = 0.0
    anchor_y = 0.0
    for i, cmd in enumerate(cmds):
        if i == seg_idx:
            if isinstance(cmd, CurveTo):
                first, second = split_cubic(cx, cy, cmd.x1, cmd.y1,
                                            cmd.x2, cmd.y2, cmd.x, cmd.y, t)
                first_new_idx = len(result)
                anchor_x = first[4]
                anchor_y = first[5]
                result.append(CurveTo(x1=first[0], y1=first[1],
                                      x2=first[2], y2=first[3],
                                      x=first[4], y=first[5]))
                result.append(CurveTo(x1=second[0], y1=second[1],
                                      x2=second[2], y2=second[3],
                                      x=second[4], y=second[5]))
                cx, cy = cmd.x, cmd.y
                continue
            if isinstance(cmd, QuadTo):
                q1, q2 = split_quad_cmd_at((cx, cy), cmd.x1, cmd.y1, cmd.x, cmd.y, t)
                first_new_idx = len(result)
                anchor_x = q1.x
                anchor_y = q1.y
                result.append(q1)
                result.append(q2)
                cx, cy = cmd.x, cmd.y
                continue
            if isinstance(cmd, LineTo):
                mx = lerp(cx, cmd.x, t)
                my = lerp(cy, cmd.y, t)
                first_new_idx = len(result)
                anchor_x = mx
                anchor_y = my
                result.append(LineTo(mx, my))
                result.append(LineTo(cmd.x, cmd.y))
                cx, cy = cmd.x, cmd.y
                continue
            if isinstance(cmd, ClosePath):
                mx = lerp(cx, sx, t)
                my = lerp(cy, sy, t)
                first_new_idx = len(result)
                anchor_x = mx
                anchor_y = my
                result.append(LineTo(mx, my))
                result.append(ClosePath())
                cx, cy = sx, sy
                continue
        if isinstance(cmd, MoveTo):
            cx, cy = cmd.x, cmd.y
            sx, sy = cmd.x, cmd.y
        elif isinstance(cmd, ClosePath):
            cx, cy = sx, sy
        else:
            ep = cmd_endpoint(cmd)
            if ep is not None:
                cx, cy = ep
        result.append(cmd)
    return InsertAnchorResult(
        commands=result, first_new_idx=first_new_idx,
        anchor_x=anchor_x, anchor_y=anchor_y,
    )


# ── Liang-Barsky (eraser clipping) ───────────────────────


def liang_barsky_t_min(
    x1: float, y1: float, x2: float, y2: float,
    min_x: float, min_y: float, max_x: float, max_y: float,
) -> float:
    dx = x2 - x1
    dy = y2 - y1
    t_min = 0.0
    for p, q in [(-dx, x1 - min_x), (dx, max_x - x1),
                 (-dy, y1 - min_y), (dy, max_y - y1)]:
        if abs(p) >= 1e-12 and p < 0.0:
            t_min = max(t_min, q / p)
    return max(0.0, min(1.0, t_min))


def liang_barsky_t_max(
    x1: float, y1: float, x2: float, y2: float,
    min_x: float, min_y: float, max_x: float, max_y: float,
) -> float:
    dx = x2 - x1
    dy = y2 - y1
    t_max = 1.0
    for p, q in [(-dx, x1 - min_x), (dx, max_x - x1),
                 (-dy, y1 - min_y), (dy, max_y - y1)]:
        if abs(p) >= 1e-12 and p > 0.0:
            t_max = min(t_max, q / p)
    return max(0.0, min(1.0, t_max))


def line_segment_intersects_rect(
    x1: float, y1: float, x2: float, y2: float,
    min_x: float, min_y: float, max_x: float, max_y: float,
) -> bool:
    if min_x <= x1 <= max_x and min_y <= y1 <= max_y:
        return True
    if min_x <= x2 <= max_x and min_y <= y2 <= max_y:
        return True
    t_min = 0.0
    t_max = 1.0
    dx = x2 - x1
    dy = y2 - y1
    for p, q in [(-dx, x1 - min_x), (dx, max_x - x1),
                 (-dy, y1 - min_y), (dy, max_y - y1)]:
        if abs(p) < 1e-12:
            if q < 0.0:
                return False
        else:
            t = q / p
            if p < 0.0:
                t_min = max(t_min, t)
            else:
                t_max = min(t_max, t)
            if t_min > t_max:
                return False
    return True


# ── Eraser (find_eraser_hit + split_path_at_eraser) ──────


@dataclass(frozen=True)
class EraserHit:
    first_flat_idx: int
    last_flat_idx: int
    entry_t_seg: float
    entry: tuple[float, float]
    exit_t_seg: float
    exit_pt: tuple[float, float]


def find_eraser_hit(
    flat: list[tuple[float, float]],
    min_x: float, min_y: float, max_x: float, max_y: float,
) -> EraserHit | None:
    """Walk the flattened polyline and return the first contiguous
    run of segments that intersect the rect."""
    n = len(flat)
    if n < 2:
        return None
    first_hit = -1
    last_hit = -1
    for i in range(n - 1):
        x1, y1 = flat[i]
        x2, y2 = flat[i + 1]
        if line_segment_intersects_rect(x1, y1, x2, y2,
                                         min_x, min_y, max_x, max_y):
            if first_hit < 0:
                first_hit = i
            last_hit = i
        elif first_hit >= 0:
            break
    if first_hit < 0:
        return None

    ex1, ey1 = flat[first_hit]
    ex2, ey2 = flat[first_hit + 1]
    if min_x <= ex1 <= max_x and min_y <= ey1 <= max_y:
        entry_t_seg = 0.0
    else:
        entry_t_seg = liang_barsky_t_min(ex1, ey1, ex2, ey2,
                                          min_x, min_y, max_x, max_y)
    entry = (ex1 + entry_t_seg * (ex2 - ex1),
             ey1 + entry_t_seg * (ey2 - ey1))

    lx1, ly1 = flat[last_hit]
    lx2, ly2 = flat[last_hit + 1]
    if min_x <= lx2 <= max_x and min_y <= ly2 <= max_y:
        exit_t_seg = 1.0
    else:
        exit_t_seg = liang_barsky_t_max(lx1, ly1, lx2, ly2,
                                         min_x, min_y, max_x, max_y)
    exit_pt = (lx1 + exit_t_seg * (lx2 - lx1),
               ly1 + exit_t_seg * (ly2 - ly1))

    return EraserHit(first_flat_idx=first_hit, last_flat_idx=last_hit,
                     entry_t_seg=entry_t_seg, entry=entry,
                     exit_t_seg=exit_t_seg, exit_pt=exit_pt)


def flat_index_to_cmd_and_t(cmds, flat_idx: int, t_on_seg: float) -> tuple[int, float]:
    """Map (flat_idx, t_on_seg) back to (cmd_idx, t) on the command list."""
    steps = FLATTEN_STEPS
    flat_count = 0
    for i, cmd in enumerate(cmds):
        if isinstance(cmd, MoveTo):
            segs = 0
        elif isinstance(cmd, LineTo):
            segs = 1
        elif isinstance(cmd, (CurveTo, QuadTo)):
            segs = steps
        elif isinstance(cmd, ClosePath):
            segs = 1
        else:
            segs = 1
        if segs > 0 and flat_idx < flat_count + segs:
            local = flat_idx - flat_count
            t = (local + t_on_seg) / segs
            return (i, max(0.0, min(1.0, t)))
        flat_count += segs
    return (max(0, len(cmds) - 1), 1.0)


def entry_cmd(cmd: PathCommand, start: tuple[float, float], t: float) -> PathCommand:
    """First half of a command split at ``t``."""
    if isinstance(cmd, CurveTo):
        return split_cubic_cmd_at(start, cmd.x1, cmd.y1, cmd.x2, cmd.y2,
                                  cmd.x, cmd.y, t)[0]
    if isinstance(cmd, QuadTo):
        return split_quad_cmd_at(start, cmd.x1, cmd.y1, cmd.x, cmd.y, t)[0]
    ep = cmd_endpoint(cmd) or start
    return LineTo(start[0] + t * (ep[0] - start[0]),
                  start[1] + t * (ep[1] - start[1]))


def exit_cmd(cmd: PathCommand, start: tuple[float, float], t: float) -> PathCommand:
    """Second half of a command split at ``t``."""
    if isinstance(cmd, CurveTo):
        return split_cubic_cmd_at(start, cmd.x1, cmd.y1, cmd.x2, cmd.y2,
                                  cmd.x, cmd.y, t)[1]
    if isinstance(cmd, QuadTo):
        return split_quad_cmd_at(start, cmd.x1, cmd.y1, cmd.x, cmd.y, t)[1]
    ep = cmd_endpoint(cmd) or start
    return LineTo(ep[0], ep[1])


def split_path_at_eraser(cmds, hit: EraserHit, is_closed: bool) -> list[list]:
    """Cut ``cmds`` at the eraser hit."""
    cmds = list(cmds)
    entry_cmd_idx, entry_t = flat_index_to_cmd_and_t(
        cmds, hit.first_flat_idx, hit.entry_t_seg)
    exit_cmd_idx, exit_t = flat_index_to_cmd_and_t(
        cmds, hit.last_flat_idx, hit.exit_t_seg)
    starts = cmd_start_points(cmds)

    if is_closed:
        drawing = [(i, c) for i, c in enumerate(cmds)
                   if not isinstance(c, ClosePath)]
        if not drawing:
            return []
        open_cmds: list = [MoveTo(hit.exit_pt[0], hit.exit_pt[1])]
        if exit_t < 1.0 - 1e-9:
            for idx, c in drawing:
                if idx == exit_cmd_idx:
                    open_cmds.append(exit_cmd(c, starts[idx], exit_t))
                    break
        resume = exit_cmd_idx + 1
        for idx, c in drawing:
            if resume <= idx < len(cmds):
                open_cmds.append(c)
        if drawing and isinstance(drawing[0][1], MoveTo):
            mv = drawing[0][1]
            open_cmds.append(LineTo(mv.x, mv.y))
        for idx, c in drawing:
            if 1 <= idx < entry_cmd_idx:
                open_cmds.append(c)
        if entry_t > 1e-9:
            open_cmds.append(entry_cmd(cmds[entry_cmd_idx],
                                       starts[entry_cmd_idx], entry_t))
        else:
            open_cmds.append(LineTo(hit.entry[0], hit.entry[1]))
        return [open_cmds] if len(open_cmds) >= 2 else []

    # Open path.
    part1: list = list(cmds[:entry_cmd_idx])
    if entry_t > 1e-9:
        part1.append(entry_cmd(cmds[entry_cmd_idx],
                               starts[entry_cmd_idx], entry_t))
    else:
        part1.append(LineTo(hit.entry[0], hit.entry[1]))
    part2: list = [MoveTo(hit.exit_pt[0], hit.exit_pt[1])]
    if exit_t < 1.0 - 1e-9:
        part2.append(exit_cmd(cmds[exit_cmd_idx],
                              starts[exit_cmd_idx], exit_t))
    if exit_cmd_idx + 1 < len(cmds):
        for c in cmds[exit_cmd_idx + 1:]:
            if not isinstance(c, ClosePath):
                part2.append(c)
    result: list[list] = []
    if _fragment_has_extent(part1):
        result.append(part1)
    if _fragment_has_extent(part2):
        result.append(part2)
    return result


def _fragment_has_extent(frag: list) -> bool:
    """Whether an eraser fragment has any length: some command ends away
    from the fragment's start. A press that lands ON an open path's first
    point enters the eraser at that point, and the "before the entry"
    fragment is then ``M p L p``, two commands and no length; keeping it
    left an invisible, zero-length element behind every such erase
    (PATH_ERASER_TOOL.md § Algorithm, step 6)."""
    if not frag:
        return False
    start = cmd_endpoint(frag[0])
    if start is None:
        return False
    return any(p is not None and p != start
               for p in (cmd_endpoint(c) for c in frag[1:]))


# Path / PolygonSet adapters.
#
# Blob Brush's commit path needs to hand PathCommand geometry to the
# algorithms.boolean module (which speaks in PolygonSet / Ring terms)
# and then convert the unioned / subtracted result back to a
# list[PathCommand] for the new element's d field. The algorithm
# module is deliberately geometry-only; this pair is the element-level
# bridge.
#
# PolygonSet is list[Ring], Ring is list[tuple[float, float]] -- same
# shape as live.flatten_path_to_rings, which we reuse verbatim for the
# forward direction. The reverse direction emits
# MoveTo + LineTo* + ClosePath per ring.


def path_to_polygon_set(
    d: list[PathCommand],
) -> list[list[tuple[float, float]]]:
    """Flatten a PathCommand list to the PolygonSet shape expected by
    algorithms.boolean. Alias for live.flatten_path_to_rings, named
    to match BLOB_BRUSH_TOOL.md Commit pipeline.
    """
    from geometry.live import flatten_path_to_rings
    return flatten_path_to_rings(d)


def polygon_set_to_path(
    ps: list[list[tuple[float, float]]],
) -> list[PathCommand]:
    """Emit a PathCommand list from a PolygonSet. One
    MoveTo + LineTo* + ClosePath subpath per ring. Rings with fewer
    than 3 vertices are dropped.
    """
    out: list[PathCommand] = []
    for ring in ps:
        if len(ring) < 3:
            continue
        x0, y0 = ring[0]
        out.append(MoveTo(x0, y0))
        for x, y in ring[1:]:
            out.append(LineTo(x, y))
        out.append(ClosePath())
    return out
