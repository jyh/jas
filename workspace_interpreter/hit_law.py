"""The hit test's law: a click hits what is painted, not a bounding box.

The statement is `transcripts/SELECTION_TOOL.md` § Hit test: painted
geometry; this module is its executable meaning, and the Rust and
Swift ports mirror it function for function (`hit_law.rs`,
`HitLaw.swift`). `doc_primitives.hit_test` and `hit_test_deep` walk
the document and ask `painted_hit` / `leaf_painted_hit` about each
element.

The geometry it reads comes from the domain layer (`geometry.element`,
`geometry.live`), which the interpreter already computes through.
"""

from __future__ import annotations

import math

HIT_TOLERANCE = 3.0
"""How far from a painted edge a click still hits, in document units."""

CURVE_STEPS = 20
"""Line segments per Bezier segment; the path flattener's own count."""

ELLIPSE_SIDES = 64
"""Sides of the polygon that stands in for a circle or ellipse outline."""


# ── Geometry helpers ─────────────────────────────────────


def _dist_to_segment(px, py, ax, ay, bx, by) -> float:
    dx, dy = bx - ax, by - ay
    len2 = dx * dx + dy * dy
    if len2 == 0.0:
        return math.hypot(px - ax, py - ay)
    t = ((px - ax) * dx + (py - ay) * dy) / len2
    t = max(0.0, min(1.0, t))
    return math.hypot(px - (ax + t * dx), py - (ay + t * dy))


def _dist_to_outline(px, py, polylines) -> float:
    """Distance to the nearest segment of any (points, closed) polyline."""
    best = math.inf
    for pts, closed in polylines:
        n = len(pts)
        if n == 1:
            best = min(best, math.hypot(px - pts[0][0], py - pts[0][1]))
            continue
        last = n if closed else n - 1
        for i in range(last):
            ax, ay = pts[i]
            bx, by = pts[(i + 1) % n]
            best = min(best, _dist_to_segment(px, py, ax, ay, bx, by))
    return best


def _compose_to_doc(to_doc, own):
    """Compose an outer local-to-document transform with an inner one."""
    if to_doc is None:
        return own
    if own is None:
        return to_doc
    return to_doc.multiply(own)


def _dist_to_ellipse(vx: float, vy: float, a: float, b: float, c: float, d: float, r: float) -> float:
    """Exact Euclidean distance from (vx, vy) to the ellipse M * disk(r),
    where M = [[a, c], [b, d]]."""
    s11 = a * a + c * c
    s12 = a * b + c * d
    s22 = b * b + d * d
    tr = s11 + s22
    diff = s11 - s22
    h = math.hypot(diff, 2.0 * s12)
    l1 = 0.5 * (tr + h)
    l2 = max(0.0, 0.5 * (tr - h))
    e0 = r * math.sqrt(l1)
    e1 = r * math.sqrt(l2)
    if e0 <= 1e-15:
        return math.hypot(vx, vy)
    if e0 - e1 <= 1e-12 * e0:
        return max(0.0, math.hypot(vx, vy) - e0)
    if s11 >= s22:
        qx, qy = 0.5 * (h + diff), s12
    else:
        qx, qy = s12, 0.5 * (h - diff)
    qlen = math.hypot(qx, qy)
    if qlen <= 1e-15:
        qx, qy = 1.0, 0.0
    else:
        qx, qy = qx / qlen, qy / qlen
    y0 = abs(vx * qx + vy * qy)
    y1 = abs(-vx * qy + vy * qx)
    if e1 <= 1e-12 * e0:
        return math.hypot(max(0.0, y0 - e0), y1)
    z0 = y0 / e0
    z1 = y1 / e1
    if z0 * z0 + z1 * z1 <= 1.0:
        return 0.0
    if y1 == 0.0:
        return y0 - e0
    ratio = (e0 / e1) ** 2
    lo = 0.0
    hi = math.hypot(ratio * z0, z1) - 1.0
    for _ in range(54):
        mid = 0.5 * (lo + hi)
        t0 = (ratio * z0) / (mid + ratio)
        t1 = z1 / (mid + 1.0)
        if t0 * t0 + t1 * t1 > 1.0:
            lo = mid
        else:
            hi = mid
    s = 0.5 * (lo + hi)
    x0 = (ratio * y0) / (s + ratio)
    x1 = y1 / (s + 1.0)
    return math.hypot(x0 - y0, x1 - y1)


def _dist_to_transformed_segment(
    dx: float, dy: float, lx: float, ly: float,
    ax: float, ay: float, bx: float, by: float,
    t, r: float,
) -> float:
    """Document-space distance from (dx, dy) = t(lx, ly) to the transformed
    stroke capsule t(capsule([A, B], r))."""
    pax, pay = t.apply_point(ax, ay)
    pbx, pby = t.apply_point(bx, by)
    if r <= 0.0:
        return _dist_to_segment(dx, dy, pax, pay, pbx, pby)
    if _dist_to_segment(lx, ly, ax, ay, bx, by) <= r:
        return 0.0
    ux, uy = pbx - pax, pby - pay
    seg_len = math.hypot(ux, uy)
    if seg_len <= 1e-15:
        return _dist_to_ellipse(dx - pax, dy - pay, t.a, t.b, t.c, t.d, r)
    ex, ey = ux / seg_len, uy / seg_len
    nx, ny = -ey, ex
    vx, vy = dx - pax, dy - pay
    if vx * nx + vy * ny < 0.0:
        nx, ny = -nx, -ny
    gx = t.a * nx + t.b * ny
    gy = t.c * nx + t.d * ny
    glen = math.hypot(gx, gy)
    w_perp = r * glen
    v_n = vx * nx + vy * ny
    if v_n >= w_perp:
        if glen > 1e-15:
            ux_loc = r * gx / glen
            uy_loc = r * gy / glen
            del_x = t.a * ux_loc + t.c * uy_loc
            del_y = t.b * ux_loc + t.d * uy_loc
        else:
            del_x = del_y = 0.0
        s_par = (vx - del_x) * ex + (vy - del_y) * ey
        if 0.0 <= s_par <= seg_len:
            return v_n - w_perp
    return min(
        _dist_to_ellipse(dx - pax, dy - pay, t.a, t.b, t.c, t.d, r),
        _dist_to_ellipse(dx - pbx, dy - pby, t.a, t.b, t.c, t.d, r),
    )


def _dist_to_transformed_outline(
    dx: float, dy: float, lx: float, ly: float,
    polylines, t, r: float,
) -> float:
    """Document-space distance from (dx, dy) to t(polylines) expanded in local
    coordinates by stroke reach r."""
    best = math.inf
    for pts, closed in polylines:
        n = len(pts)
        if n == 1:
            px0, py0 = t.apply_point(pts[0][0], pts[0][1])
            d = (math.hypot(dx - px0, dy - py0) if r <= 0.0
                 else _dist_to_ellipse(dx - px0, dy - py0, t.a, t.b, t.c, t.d, r))
            best = min(best, d)
            continue
        last = n if closed else n - 1
        for i in range(last):
            ax, ay = pts[i]
            bx, by = pts[(i + 1) % n]
            best = min(best, _dist_to_transformed_segment(dx, dy, lx, ly, ax, ay, bx, by, t, r))
            if best == 0.0:
                return 0.0
    return best


def _winding(px, py, ring) -> int:
    """Winding number of `ring` (implicitly closed) around the point."""
    w = 0
    n = len(ring)
    for i in range(n):
        ax, ay = ring[i]
        bx, by = ring[(i + 1) % n]
        if ay <= py:
            if by > py and (bx - ax) * (py - ay) - (px - ax) * (by - ay) > 0:
                w += 1
        elif by <= py and (bx - ax) * (py - ay) - (px - ax) * (by - ay) < 0:
            w -= 1
    return w


def _inside_rings(px, py, rings, even_odd: bool) -> bool:
    total = 0
    for ring in rings:
        if len(ring) >= 3:
            total += _winding(px, py, ring)
    return (total % 2 != 0) if even_odd else (total != 0)


def _ellipse_polygon(cx, cy, rx, ry):
    return [(cx + rx * math.cos(2 * math.pi * k / ELLIPSE_SIDES),
             cy + ry * math.sin(2 * math.pi * k / ELLIPSE_SIDES))
            for k in range(ELLIPSE_SIDES)]


def path_subpaths(d) -> list[tuple[list[tuple[float, float]], bool]]:
    """Flatten path commands to one (points, closed) polyline per subpath.

    Unlike `flatten_path_commands`, a MoveTo starts a NEW polyline, so
    nothing is drawn between one subpath's end and the next one's
    start. Smooth curves and arcs go straight to their end point, as in
    the path flattener.
    """
    from geometry.element import ClosePath, CurveTo, MoveTo, QuadTo

    out: list[tuple[list[tuple[float, float]], bool]] = []
    cur: list[tuple[float, float]] = []
    cx = cy = 0.0
    sx = sy = 0.0

    def flush(closed: bool):
        nonlocal cur
        if cur:
            out.append((cur, closed))
        cur = []

    for cmd in d:
        if isinstance(cmd, MoveTo):
            flush(False)
            cur = [(cmd.x, cmd.y)]
            cx, cy = sx, sy = cmd.x, cmd.y
        elif isinstance(cmd, ClosePath):
            flush(True)
            cx, cy = sx, sy
        else:
            if not cur:
                cur = [(cx, cy)]
            if isinstance(cmd, CurveTo):
                for i in range(1, CURVE_STEPS + 1):
                    t = i / CURVE_STEPS
                    mt = 1.0 - t
                    cur.append((
                        mt ** 3 * cx + 3 * mt ** 2 * t * cmd.x1
                        + 3 * mt * t ** 2 * cmd.x2 + t ** 3 * cmd.x,
                        mt ** 3 * cy + 3 * mt ** 2 * t * cmd.y1
                        + 3 * mt * t ** 2 * cmd.y2 + t ** 3 * cmd.y))
            elif isinstance(cmd, QuadTo):
                for i in range(1, CURVE_STEPS + 1):
                    t = i / CURVE_STEPS
                    mt = 1.0 - t
                    cur.append((
                        mt ** 2 * cx + 2 * mt * t * cmd.x1 + t ** 2 * cmd.x,
                        mt ** 2 * cy + 2 * mt * t * cmd.y1 + t ** 2 * cmd.y))
            else:
                # LineTo, SmoothCurveTo, SmoothQuadTo, ArcTo
                cur.append((cmd.x, cmd.y))
            cx, cy = cmd.x, cmd.y
    flush(False)
    return out


# ── The law ──────────────────────────────────────────────


def _outline(elem, resolver):
    """(points, closed) polylines for a leaf, or None when the leaf is
    hit by its bounding box instead (text)."""
    from geometry.element import (
        Circle, CompoundShape, Ellipse, GeneratedElem, Line, Path, Polygon,
        Polyline, RecordedElem, Rect,
    )
    if isinstance(elem, Line):
        return [([(elem.x1, elem.y1), (elem.x2, elem.y2)], False)]
    if isinstance(elem, Rect):
        x, y, w, h = elem.x, elem.y, elem.width, elem.height
        return [([(x, y), (x + w, y), (x + w, y + h), (x, y + h)], True)]
    if isinstance(elem, Circle):
        return [(_ellipse_polygon(elem.cx, elem.cy, elem.r, elem.r), True)]
    if isinstance(elem, Ellipse):
        return [(_ellipse_polygon(elem.cx, elem.cy, elem.rx, elem.ry), True)]
    if isinstance(elem, Polyline):
        return [(list(elem.points), False)]
    if isinstance(elem, Polygon):
        return [(list(elem.points), True)]
    if isinstance(elem, Path):
        return path_subpaths(elem.d)
    if isinstance(elem, (CompoundShape, RecordedElem, GeneratedElem)):
        from geometry.live import DEFAULT_PRECISION
        return [(list(r), True) for r in elem.evaluate_with(DEFAULT_PRECISION, resolver, set())]
    return None


def _inside_fill(elem, outline, px, py) -> bool:
    from geometry.element import (
        Circle, Ellipse, FillRule, Line, LiveElement, Path, Rect,
    )
    if isinstance(elem, Line):
        return False
    if isinstance(elem, Rect):
        return (elem.x <= px <= elem.x + elem.width
                and elem.y <= py <= elem.y + elem.height)
    if isinstance(elem, Circle):
        return math.hypot(px - elem.cx, py - elem.cy) <= elem.r
    if isinstance(elem, Ellipse):
        if elem.rx <= 0 or elem.ry <= 0:
            return False
        nx, ny = (px - elem.cx) / elem.rx, (py - elem.cy) / elem.ry
        return nx * nx + ny * ny <= 1.0
    even_odd = isinstance(elem, LiveElement) or (
        isinstance(elem, Path) and elem.fill_rule == FillRule.EVENODD)
    return _inside_rings(px, py, [pts for pts, _ in outline], even_odd)


def _has_fill(elem) -> bool:
    return (getattr(elem, "fill", None) is not None
            or getattr(elem, "fill_gradient", None) is not None)


def _stroke_reach(stroke) -> float:
    from geometry.element import StrokeAlign
    return stroke.width / 2.0 if stroke.align == StrokeAlign.CENTER else stroke.width


def _box_contains(elem, px, py) -> bool:
    try:
        b = elem.bounds()
    except TypeError:
        b = elem.bounds
    return b[0] <= px <= b[0] + b[2] and b[1] <= py <= b[1] + b[3]


def to_local(elem, px, py):
    """Map a point from the parent's coordinates into `elem`'s own;
    None when the element's transform cannot be inverted."""
    t = getattr(elem, "transform", None)
    if t is None:
        return px, py
    inv = t.inverse()
    if inv is None:
        return None
    return inv.apply_point(px, py)


def leaf_painted_hit(elem, px, py, outline_mode: bool, resolver, to_doc=None) -> bool:
    """Whether a non-container element is hit at (px, py), given in its
    PARENT's coordinates. ``to_doc`` maps parent coordinates into document
    coordinates (``None`` for identity)."""
    doc_x, doc_y = (px, py) if to_doc is None else to_doc.apply_point(px, py)
    local = to_local(elem, px, py)
    if local is None:
        return False
    px, py = local
    leaf_to_doc = _compose_to_doc(to_doc, getattr(elem, "transform", None))
    from geometry.element import ReferenceElem, TransformedElem, Visibility, Within
    if isinstance(elem, TransformedElem):
        vis = Visibility.OUTLINE if outline_mode else Visibility.PREVIEW
        if elem.scale_strokes:
            inv = elem.matrix.inverse()
            if inv is None:
                return False
            lx, ly = inv.apply_point(px, py)
            return painted_hit(
                elem.child, lx, ly, vis, resolver,
                _compose_to_doc(leaf_to_doc, elem.matrix),
            )
        if blocks_hit(elem.child, vis) is None:
            return False
        from geometry.live import DEFAULT_PRECISION
        from geometry.transformed import drawn_kept
        dk = drawn_kept(elem, DEFAULT_PRECISION, resolver)
        if dk is None:
            return False
        drawn, within = dk
        return painted_hit(drawn, px, py, vis, within, leaf_to_doc)
    if isinstance(elem, ReferenceElem):
        original = elem.drawn(resolver)
        return original is not None and painted_hit(
            original, px, py, Visibility.OUTLINE if outline_mode else Visibility.PREVIEW,
            Within(resolver, elem.target), leaf_to_doc)
    outline = _outline(elem, resolver)
    if outline is None:
        return _box_contains(elem, px, py)
    if outline_mode:
        if leaf_to_doc is None:
            return _dist_to_outline(px, py, outline) <= HIT_TOLERANCE
        return _dist_to_transformed_outline(doc_x, doc_y, px, py, outline, leaf_to_doc, 0.0) <= HIT_TOLERANCE
    if _has_fill(elem) and _inside_fill(elem, outline, px, py):
        return True
    stroke = getattr(elem, "stroke", None)
    if stroke is not None:
        reach = _stroke_reach(stroke)
        if leaf_to_doc is None:
            return _dist_to_outline(px, py, outline) <= reach + HIT_TOLERANCE
        return _dist_to_transformed_outline(doc_x, doc_y, px, py, outline, leaf_to_doc, reach) <= HIT_TOLERANCE
    return False


def is_container(elem) -> bool:
    from geometry.element import Group
    return isinstance(elem, Group)  # Layer is a Group


def blocks_hit(elem, cap):
    """The effective visibility of `elem` under `cap`, or None when the
    element (and everything inside it) cannot be hit."""
    from geometry.element import Visibility
    if getattr(elem, "locked", False):
        return None
    vis = min(cap, getattr(elem, "visibility", Visibility.PREVIEW))
    return None if vis == Visibility.INVISIBLE else vis


def painted_hit(elem, px, py, cap, resolver, to_doc=None) -> bool:
    """Whether `elem` is hit at (px, py), given in its PARENT's
    coordinates, under the inherited visibility `cap`. ``to_doc`` maps parent
    coordinates to document coordinates (``None`` for identity). A group is
    hit when any child is, a transformed wrapper when its child is (under its
    own transform and matrix), and a live copy where what it draws is."""
    from geometry.element import ReferenceElem, TransformedElem, Visibility, Within
    stack = [(elem, px, py, cap, resolver, 0, to_doc)]
    while stack:
        cur, cx, cy, cur_cap, cur_res, ref_depth, cur_to_doc = stack.pop()
        vis = blocks_hit(cur, cur_cap)
        if vis is None:
            continue
        if is_container(cur):
            local = to_local(cur, cx, cy)
            if local is None:
                continue
            next_to_doc = _compose_to_doc(cur_to_doc, getattr(cur, "transform", None))
            for c in cur.children:
                stack.append((c, local[0], local[1], vis, cur_res, ref_depth, next_to_doc))
            continue
        if isinstance(cur, TransformedElem):
            local = to_local(cur, cx, cy)
            if local is None:
                continue
            after_own = _compose_to_doc(cur_to_doc, getattr(cur, "transform", None))
            if cur.scale_strokes:
                inv = cur.matrix.inverse()
                if inv is None:
                    continue
                lx, ly = inv.apply_point(local[0], local[1])
                stack.append((
                    cur.child, lx, ly, vis, cur_res, ref_depth,
                    _compose_to_doc(after_own, cur.matrix),
                ))
                continue
            if blocks_hit(cur.child, vis) is None:
                continue
            is_ref = isinstance(cur.child, ReferenceElem)
            if is_ref and ref_depth >= 64:
                continue
            from geometry.live import DEFAULT_PRECISION
            from geometry.transformed import drawn_kept
            dk = drawn_kept(cur, DEFAULT_PRECISION, cur_res)
            if dk is not None:
                drawn, within = dk
                stack.append((
                    drawn, local[0], local[1], vis, within,
                    ref_depth + 1 if is_ref else ref_depth, after_own,
                ))
            continue
        if isinstance(cur, ReferenceElem):
            if ref_depth >= 64:
                continue
            local = to_local(cur, cx, cy)
            if local is None:
                continue
            after_own = _compose_to_doc(cur_to_doc, getattr(cur, "transform", None))
            original = cur.drawn(cur_res)
            if original is not None:
                stack.append((
                    original, local[0], local[1],
                    Visibility.OUTLINE if vis == Visibility.OUTLINE else Visibility.PREVIEW,
                    Within(cur_res, cur.target), ref_depth + 1, after_own,
                ))
            continue
        if leaf_painted_hit(cur, cx, cy, vis == Visibility.OUTLINE, cur_res, cur_to_doc):
            return True
    return False


def deep_hit(elem, path, px, py, cap, resolver, to_doc=None):
    """The deepest painted leaf under (px, py) inside `elem`, as a path,
    or None. Coordinates are in `elem`'s PARENT's space."""
    stack = [(elem, path, px, py, cap, to_doc)]
    while stack:
        cur, cur_path, cx, cy, cur_cap, cur_to_doc = stack.pop()
        vis = blocks_hit(cur, cur_cap)
        if vis is None:
            continue
        if is_container(cur):
            local = to_local(cur, cx, cy)
            if local is None:
                continue
            next_to_doc = _compose_to_doc(cur_to_doc, getattr(cur, "transform", None))
            for i, c in enumerate(cur.children):
                stack.append((c, cur_path + [i], local[0], local[1], vis, next_to_doc))
            continue
        if painted_hit(cur, cx, cy, vis, resolver, cur_to_doc):
            return cur_path
    return None
