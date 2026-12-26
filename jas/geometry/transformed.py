"""Geometry for the live transform operation (council 2026-10-16, ruling 4).

Pure helpers for Release Transform (``TransformedElem.released``), mirroring ``jas_dioxus/src/geometry/transformed.rs`` line for line.
"""

from __future__ import annotations

import dataclasses
import math

from geometry.element import (
    ELLIPSE_KAPPA,
    ArcTo,
    BlendMode,
    ClosePath,
    CompoundShape,
    CurveTo,
    Element,
    Ellipse,
    GeneratedElem,
    Group,
    Line,
    LineTo,
    MoveTo,
    Path,
    PathCommand,
    Polygon,
    Polyline,
    QuadTo,
    RecordedElem,
    Rect,
    ReferenceElem,
    SmoothCurveTo,
    SmoothQuadTo,
    Stroke,
    StrokeWidthPoint,
    Transform,
    TransformedElem,
)


def ellipse_axes_through(
    m: Transform, rx: float, ry: float, rotation: float
) -> tuple[float, float, float, float, bool]:
    """The axes of an ellipse's image under the linear part of ``m``.

    Mirrors Rust ``ellipse_axes_through`` in ``geometry/transformed.rs``.
    Returns ``(s1, s2, phi, theta, mirrored)``.
    """
    cr = math.cos(rotation)
    sr = math.sin(rotation)
    a = (m.a * cr + m.c * sr) * rx
    b = (-m.a * sr + m.c * cr) * ry
    c = (m.b * cr + m.d * sr) * rx
    d = (-m.b * sr + m.d * cr) * ry
    mirrored = (a * d - b * c) < 0.0
    if mirrored:
        b = -b
        d = -d
    e = (a + d) / 2.0
    f = (a - d) / 2.0
    g = (c + b) / 2.0
    h = (c - b) / 2.0
    q = math.sqrt(e * e + h * h)
    r = math.sqrt(f * f + g * g)
    a1 = math.atan2(g, f)
    a2 = math.atan2(h, e)
    return (q + r, max(q - r, 0.0), (a2 + a1) / 2.0, (a2 - a1) / 2.0, mirrored)


def map_path_commands(
    path: tuple[PathCommand, ...] | list[PathCommand],
    m: Transform,
) -> tuple[PathCommand, ...]:
    """Every coordinate of ``path`` mapped through ``m``.
    Mirrors Rust ``map_path_commands``."""
    out: list[PathCommand] = []
    for cmd in path:
        if isinstance(cmd, MoveTo):
            x, y = m.apply_point(cmd.x, cmd.y)
            out.append(MoveTo(x=x, y=y))
        elif isinstance(cmd, LineTo):
            x, y = m.apply_point(cmd.x, cmd.y)
            out.append(LineTo(x=x, y=y))
        elif isinstance(cmd, CurveTo):
            x1, y1 = m.apply_point(cmd.x1, cmd.y1)
            x2, y2 = m.apply_point(cmd.x2, cmd.y2)
            x, y = m.apply_point(cmd.x, cmd.y)
            out.append(CurveTo(x1=x1, y1=y1, x2=x2, y2=y2, x=x, y=y))
        elif isinstance(cmd, QuadTo):
            x1, y1 = m.apply_point(cmd.x1, cmd.y1)
            x, y = m.apply_point(cmd.x, cmd.y)
            out.append(QuadTo(x1=x1, y1=y1, x=x, y=y))
        elif isinstance(cmd, SmoothCurveTo):
            x2, y2 = m.apply_point(cmd.x2, cmd.y2)
            x, y = m.apply_point(cmd.x, cmd.y)
            out.append(SmoothCurveTo(x2=x2, y2=y2, x=x, y=y))
        elif isinstance(cmd, SmoothQuadTo):
            x, y = m.apply_point(cmd.x, cmd.y)
            out.append(SmoothQuadTo(x=x, y=y))
        elif isinstance(cmd, ArcTo):
            rx, ry, rot, _, mirrored = ellipse_axes_through(
                m, cmd.rx, cmd.ry, math.radians(cmd.x_rotation)
            )
            x, y = m.apply_point(cmd.x, cmd.y)
            out.append(ArcTo(
                rx=rx,
                ry=ry,
                x_rotation=math.degrees(rot),
                large_arc=cmd.large_arc,
                sweep=(cmd.sweep != mirrored),
                x=x,
                y=y,
            ))
        elif isinstance(cmd, ClosePath):
            out.append(ClosePath())
    return tuple(out)


def uniform_scale(t: Transform) -> float:
    """``sqrt(|det(t)|)``: the uniform stroke scale ``t`` applies."""
    return math.sqrt(abs(t.a * t.d - t.b * t.c))


def _scaled_stroke(s: Stroke | None, k: float) -> Stroke | None:
    if s is None:
        return None
    if k == 1.0:
        return s
    return dataclasses.replace(
        s,
        width=s.width * k,
        dash_pattern=tuple(d * k for d in s.dash_pattern),
        dash_offset=s.dash_offset * k,
    )


def rect_geometry_path(e: Rect) -> tuple[PathCommand, ...]:
    """A rect's outline as path commands (corner radii included).
    Mirrors Rust ``rounded_rect_path`` in ``painter/element_render.rs``."""
    x, y, w, h, rx_in, ry_in = e.x, e.y, e.width, e.height, e.rx, e.ry
    if rx_in <= 0.0 and ry_in <= 0.0:
        return (
            MoveTo(x=x, y=y),
            LineTo(x=x + w, y=y),
            LineTo(x=x + w, y=y + h),
            LineTo(x=x, y=y + h),
            ClosePath(),
        )
    rx = min(max(rx_in, 0.0), w / 2.0)
    ry = min(max(ry_in, 0.0), h / 2.0)
    # Each corner a cubic quarter of an ellipse, as jas_dioxus draws it (row 591).
    kx, ky = rx * ELLIPSE_KAPPA, ry * ELLIPSE_KAPPA
    return (
        MoveTo(x=x + rx, y=y),
        LineTo(x=x + w - rx, y=y),
        CurveTo(x1=x + w - rx + kx, y1=y, x2=x + w, y2=y + ry - ky, x=x + w, y=y + ry),
        LineTo(x=x + w, y=y + h - ry),
        CurveTo(x1=x + w, y1=y + h - ry + ky, x2=x + w - rx + kx, y2=y + h, x=x + w - rx, y=y + h),
        LineTo(x=x + rx, y=y + h),
        CurveTo(x1=x + rx - kx, y1=y + h, x2=x, y2=y + h - ry + ky, x=x, y=y + h - ry),
        LineTo(x=x, y=y + ry),
        CurveTo(x1=x, y1=y + ry - ky, x2=x + rx - kx, y2=y, x=x + rx, y=y),
        ClosePath(),
    )


def map_element_geometry(elem: Element, m: Transform) -> Element:
    """``elem`` with ``m`` baked into its coordinates and its stroke left at
    the authored width (Scale Strokes OFF). Mirrors Rust
    ``map_element_geometry`` in ``geometry/transformed.rs``."""
    return _map_with(elem, m, 1.0)


def _scaled_widths(points: tuple[StrokeWidthPoint, ...], k: float) -> tuple[StrokeWidthPoint, ...]:
    return tuple(dataclasses.replace(p, width_left=p.width_left * k, width_right=p.width_right * k)
                 for p in points)


def _kept(child: Element, m: Transform, k: float) -> TransformedElem:
    """``child`` under ``m``, its stroke scaled by ``k`` and not by ``m``: a live
    operation of its own, for a child whose coordinates cannot hold it. ``k``
    goes onto the child as a plain scale, which scales a stroke, and comes out
    of the matrix. Mirrors Rust ``kept``."""
    if k in (0.0, 1.0):
        return TransformedElem(child=child, matrix=m, scale_strokes=False)
    return TransformedElem(child=placed_under(Transform.scale(k), child), matrix=m.multiply(Transform.scale(1.0 / k)), scale_strokes=False)


def keeps_its_operation(child: Element) -> bool:
    """Whether an operation that keeps strokes stays a live one round ``child``,
    whatever is done to end it: nothing else can hold what it does."""
    return isinstance(child, (ReferenceElem, RecordedElem, GeneratedElem))


def wearing(worn: TransformedElem, elem: Element, transform: Transform | None) -> Element:
    """``elem`` in the place of the wrapper ``worn``, looking as that did. It wears
    that itself, or, where it cannot, a group round it does (the rule of
    ``ReferenceElem.detached``). If ``elem`` has no id of its own, the wrapper's
    id is handed back to the released element (or its wrapping group) so live
    copies keep their target; the wrapper's name and lock end with it.
    ``transform`` is the wrapper's, where nothing has folded it in yet. Mirrors
    Rust ``wearing``."""
    blends = elem.blend_mode != BlendMode.NORMAL
    handed_id = worn.id if getattr(elem, "id", None) is None else None
    if worn.mask is not None or blends and (worn.opacity < 1.0 or worn.blend_mode != BlendMode.NORMAL):
        return Group(children=(elem,), id=handed_id, opacity=worn.opacity, transform=transform,
                     visibility=worn.visibility, blend_mode=worn.blend_mode, mask=worn.mask)
    out = dataclasses.replace(
        elem if transform is None else placed_under(transform, elem),
        opacity=elem.opacity * worn.opacity,
        blend_mode=elem.blend_mode if blends else worn.blend_mode,
        visibility=min(elem.visibility, worn.visibility),
    )
    if handed_id is not None:
        out = dataclasses.replace(out, id=handed_id)
    return out


def drawn_kept(t: TransformedElem, precision: float, resolver) -> tuple[Element, object] | None:
    """What an operation that keeps strokes draws: its child with the matrix in the
    coordinates, standing where the operation did, and the resolver to draw it
    under. A live copy's original is mapped in the copy's place, and a shape that
    is its own outline is that outline. None for a copy with no original. Mirrors
    Swift ``drawnKept``."""
    from geometry.element import FillRule, Within

    def outline(rings, fill, stroke):
        cmds: list[PathCommand] = []
        for ring in rings:
            if len(ring) >= 2:
                cmds.append(MoveTo(x=ring[0][0], y=ring[0][1]))
                for rx, ry in ring[1:]:
                    cmds.append(LineTo(x=rx, y=ry))
                cmds.append(ClosePath())
        shape = Path(d=tuple(cmds), fill=fill, stroke=stroke, fill_rule=FillRule.EVENODD)
        there = Group(
            children=(shape,),
            opacity=t.child.opacity,
            transform=t.child.transform,
            visibility=t.child.visibility,
            blend_mode=t.child.blend_mode,
            mask=t.child.mask,
            locked=t.child.locked,
        )
        return (_map_with(there, t.matrix, 1.0), resolver)

    child = t.child
    if isinstance(child, ReferenceElem):
        original = child.drawn(resolver)
        if original is None:
            return None
        there = Group(
            children=(original,),
            opacity=child.opacity,
            transform=child.transform,
            visibility=child.visibility,
            blend_mode=child.blend_mode,
            mask=child.mask,
            locked=child.locked,
        )
        return (_map_with(there, t.matrix, 1.0), Within(resolver, child.target))
    if isinstance(child, (RecordedElem, GeneratedElem)):
        rings = child.evaluate_with(precision, resolver, set())
        return outline(rings, child.fill, child.stroke)
    return (_map_with(child, t.matrix, 1.0), resolver)


def placed_under(over: Transform, elem: Element) -> Element:
    """``elem``, standing under ``over`` from here on, and its mask with it.
    Mirrors Rust ``place_under``."""
    def under(t: Transform | None) -> Transform:
        return over if t is None else over.multiply(t)
    mask = elem.mask
    if mask is not None and not mask.linked:
        mask = dataclasses.replace(mask, unlink_transform=under(mask.unlink_transform))
    return dataclasses.replace(elem, transform=under(elem.transform), mask=mask)


def _map_with(elem: Element, m_in: Transform, k_in: float) -> Element:
    """``elem`` under ``m_in``, its stroke scaled by ``k_in``, and its mask with
    it: the artwork is mapped as the shape is, whether it follows the shape's
    transform or stands where it was unlinked. What is left on the transform (a
    text's matrix, an ellipse's turn) a linked mask still follows. Mirrors Rust
    ``map_with``."""
    out = _map_shape(elem, m_in, k_in)
    mask = elem.mask
    if mask is None or keeps_its_operation(elem):
        return out
    stands = elem.transform if mask.linked else mask.unlink_transform
    m, k = (m_in, k_in) if stands is None else (m_in.multiply(stands), k_in * uniform_scale(stands))
    if mask.linked and out.transform == m:
        return out
    back = out.transform.inverse() if mask.linked and out.transform is not None else None
    if back is not None:
        m = back.multiply(m)
    return dataclasses.replace(
        out, mask=dataclasses.replace(mask, subtree=_map_with(mask.subtree, m, k), unlink_transform=None))


def _map_shape(elem: Element, m_in: Transform, k_in: float) -> Element:
    own = getattr(elem, "transform", None)
    if own is not None:
        m = m_in.multiply(own)
        k = k_in * uniform_scale(own)
    else:
        m = m_in
        k = k_in
    axis_aligned = (m.b == 0.0 and m.c == 0.0)
    if isinstance(elem, Rect) and axis_aligned:
        x0, y0 = m.apply_point(elem.x, elem.y)
        x1, y1 = m.apply_point(elem.x + elem.width, elem.y + elem.height)
        return dataclasses.replace(
            elem,
            x=min(x0, x1),
            y=min(y0, y1),
            width=abs(x1 - x0),
            height=abs(y1 - y0),
            rx=elem.rx * abs(m.a),
            ry=elem.ry * abs(m.d),
            stroke=_scaled_stroke(elem.stroke, k),
            transform=None,
        )
    if isinstance(elem, Rect):
        d = rect_geometry_path(elem)
        return Path(
            d=map_path_commands(d, m),
            fill=elem.fill,
            stroke=_scaled_stroke(elem.stroke, k),
            width_points=(),
            opacity=elem.opacity,
            transform=None,
            locked=elem.locked,
            visibility=elem.visibility,
            blend_mode=elem.blend_mode,
            mask=elem.mask,
            fill_gradient=elem.fill_gradient,
            stroke_gradient=elem.stroke_gradient,
            name=elem.name,
            id=elem.id,
        )
    if isinstance(elem, Ellipse):
        rx, ry, rot, _, _ = ellipse_axes_through(m, elem.rx, elem.ry, 0.0)
        cx, cy = m.apply_point(elem.cx, elem.cy)
        out_transform = (
            None if rot == 0.0
            else Transform.rotate(math.degrees(rot)).around_point(cx, cy)
        )
        return dataclasses.replace(
            elem,
            cx=cx,
            cy=cy,
            rx=rx,
            ry=ry,
            stroke=_scaled_stroke(elem.stroke, k),
            transform=out_transform,
        )
    if isinstance(elem, Line):
        x1, y1 = m.apply_point(elem.x1, elem.y1)
        x2, y2 = m.apply_point(elem.x2, elem.y2)
        return dataclasses.replace(
            elem,
            x1=x1,
            y1=y1,
            x2=x2,
            y2=y2,
            stroke=_scaled_stroke(elem.stroke, k),
            width_points=_scaled_widths(elem.width_points, k),
            transform=None,
        )
    if isinstance(elem, Polyline):
        return dataclasses.replace(
            elem,
            points=tuple(m.apply_point(x, y) for x, y in elem.points),
            stroke=_scaled_stroke(elem.stroke, k),
            transform=None,
        )
    if isinstance(elem, Polygon):
        return dataclasses.replace(
            elem,
            points=tuple(m.apply_point(x, y) for x, y in elem.points),
            stroke=_scaled_stroke(elem.stroke, k),
            transform=None,
        )
    if isinstance(elem, Path):
        return dataclasses.replace(
            elem,
            d=map_path_commands(elem.d, m),
            stroke=_scaled_stroke(elem.stroke, k),
            width_points=_scaled_widths(elem.width_points, k),
            transform=None,
        )
    if isinstance(elem, Group):  # Layer is a Group subclass
        return dataclasses.replace(
            elem,
            children=tuple(_map_with(c, m, k) for c in elem.children),
            transform=None,
        )
    if isinstance(elem, TransformedElem):
        if elem.scale_strokes:
            out = wearing(elem, _map_with(
                elem.child,
                m.multiply(elem.matrix),
                k * uniform_scale(elem.matrix),
            ), None)
            return dataclasses.replace(out, locked=out.locked or elem.locked)
        inner = _kept(elem.child, m.multiply(elem.matrix), k)
        return dataclasses.replace(
            elem,
            child=inner.child,
            matrix=inner.matrix,
            transform=None,
        )
    if isinstance(elem, CompoundShape):
        # The stroke goes round what the operands make, so they carry the map.
        return dataclasses.replace(
            elem,
            operands=tuple(_map_with(c, m, k) for c in elem.operands),
            stroke=_scaled_stroke(elem.stroke, k),
            transform=None,
        )
    if keeps_its_operation(elem):
        return _kept(elem, m_in, k_in)
    # Text / TextPath keep their glyphs and take the matrix on their transform;
    # divide any stroke by the matrix's uniform scale so the rendered width
    # stays k times the authored width (Scale Strokes OFF).
    u = uniform_scale(m)
    if u > 0.0 and getattr(elem, "stroke", None) is not None:
        return dataclasses.replace(elem, stroke=_scaled_stroke(elem.stroke, k / u), transform=m)
    return dataclasses.replace(elem, transform=m)
