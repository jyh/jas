"""Geometry for the live transform operation (council 2026-10-16, ruling 4).

Pure helpers for Release Transform (``TransformedElem.released``) under Scale
Strokes OFF, mirroring ``jas_dioxus/src/geometry/transformed.rs`` line for line.
"""

from __future__ import annotations

import dataclasses
import math

from geometry.element import (
    ArcTo,
    ClosePath,
    CurveTo,
    Element,
    Ellipse,
    Group,
    Line,
    LineTo,
    MoveTo,
    Path,
    PathCommand,
    Polygon,
    Polyline,
    QuadTo,
    Rect,
    SmoothCurveTo,
    SmoothQuadTo,
    Stroke,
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
    return (
        MoveTo(x=x + rx, y=y),
        LineTo(x=x + w - rx, y=y),
        QuadTo(x1=x + w, y1=y, x=x + w, y=y + ry),
        LineTo(x=x + w, y=y + h - ry),
        QuadTo(x1=x + w, y1=y + h, x=x + w - rx, y=y + h),
        LineTo(x=x + rx, y=y + h),
        QuadTo(x1=x, y1=y + h, x=x, y=y + h - ry),
        LineTo(x=x, y=y + ry),
        QuadTo(x1=x, y1=y, x=x + rx, y=y),
        ClosePath(),
    )


def map_element_geometry(elem: Element, m: Transform) -> Element:
    """``elem`` with ``m`` baked into its coordinates and its stroke left at
    the authored width (Scale Strokes OFF). Mirrors Rust
    ``map_element_geometry`` in ``geometry/transformed.rs``."""
    return _map_with(elem, m, 1.0)


def _map_with(elem: Element, m_in: Transform, k_in: float) -> Element:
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
            return _map_with(
                elem.child,
                m.multiply(elem.matrix),
                k * uniform_scale(elem.matrix),
            )
        return dataclasses.replace(
            elem,
            matrix=m.multiply(elem.matrix),
            transform=None,
        )
    return dataclasses.replace(elem, transform=m)
