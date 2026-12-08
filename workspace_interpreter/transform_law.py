"""The Transform-tool apply law (Scale / Rotate / Shear) — reference interpreter.

Mirrors Rust's transform helpers in ``jas_dioxus/src/interpreter/effects.rs``
(``resolve_reference_point``, ``drag_to_scale_factors``,
``drag_to_rotate_angle``, and ``drag_to_shear_params``). Pure functions over a
``Document`` and drag/pivot inputs; callers commit mutations through the held
``Model`` and op layer.
"""

from __future__ import annotations

import math
from typing import Any


def _round_half_away_from_zero(x: float) -> float:
    """Round ``x`` to the nearest integer, ties away from zero (as Rust's
    ``f64::round`` does; Python's built-in ``round`` is half-to-even)."""
    if not math.isfinite(x):
        return x
    frac, whole = math.modf(x)
    if frac >= 0.5:
        return whole + 1.0
    if frac <= -0.5:
        return whole - 1.0
    return whole


def reference_point(doc, value: Any) -> tuple[float, float]:
    """Resolve the active reference point for a transform apply.

    Uses ``value`` when it is a list or tuple whose first two items are numbers
    (never a ``bool``), returned as floats. Otherwise returns the centre of the
    union bounding box of the selected elements that resolve, measured through
    ``_resolved_geometric_bounds`` (``None`` measures ``(0, 0, 0, 0)``), or
    ``(0.0, 0.0)`` when no selected element resolves.
    """
    if isinstance(value, (list, tuple)) and len(value) >= 2:
        rx, ry = value[0], value[1]
        if (
            isinstance(rx, (int, float))
            and not isinstance(rx, bool)
            and isinstance(ry, (int, float))
            and not isinstance(ry, bool)
        ):
            return (float(rx), float(ry))

    if doc is None:
        return (0.0, 0.0)

    elements = []
    for es in doc.selection:
        elem = doc.get_element_opt(es.path)
        if elem is not None:
            elements.append(elem)
    if not elements:
        return (0.0, 0.0)

    from algorithms import align as aa
    from workspace_interpreter.effects import _resolved_geometric_bounds

    resolver_box: list[Any] = [None]

    def bounds_fn(e):
        box = _resolved_geometric_bounds(e, doc, resolver_box)
        return box if box is not None else (0.0, 0.0, 0.0, 0.0)

    x, y, w, h = aa.union_bounds(elements, bounds_fn)
    return (x + w / 2.0, y + h / 2.0)


def drag_to_scale_factors(
    px: float,
    py: float,
    cx: float,
    cy: float,
    rx: float,
    ry: float,
    shift: bool,
) -> tuple[float, float]:
    """Convert drag inputs ``(press, cursor, ref)`` to scale factors ``(sx, sy)``.

    Mirrors Rust's ``drag_to_scale_factors`` in ``effects.rs`` line for line:
    per axis ``(cursor - pivot) / (press - pivot)``, defaulting to ``1.0`` when
    ``|press - pivot| < 1e-9``; Shift forces the signed geometric mean
    ``sign(sx * sy) * sqrt(|sx * sy|)`` (``+`` at ``0.0``) onto both axes.
    """
    denom_x = px - rx
    denom_y = py - ry
    sx = 1.0 if abs(denom_x) < 1e-9 else (cx - rx) / denom_x
    sy = 1.0 if abs(denom_y) < 1e-9 else (cy - ry) / denom_y
    if shift:
        prod = sx * sy
        sign = 1.0 if prod >= 0.0 else -1.0
        mag = math.sqrt(abs(prod))
        s = sign * mag
        return (s, s)
    return (sx, sy)


def drag_to_rotate_angle(
    px: float,
    py: float,
    cx: float,
    cy: float,
    rx: float,
    ry: float,
    shift: bool,
) -> float:
    """Convert drag inputs to a rotation angle in degrees.

    The document is y-down so ``atan2`` grows clockwise on screen, while the
    rotation matrix is counter-clockwise positive; press minus cursor makes the
    selection follow the cursor. When ``shift`` is true, snaps to the nearest
    45-degree tick (half away from zero).
    """
    theta_press = math.atan2(py - ry, px - rx)
    theta_cursor = math.atan2(cy - ry, cx - rx)
    theta_deg = math.degrees(theta_press - theta_cursor)
    if shift:
        theta_deg = _round_half_away_from_zero(theta_deg / 45.0) * 45.0
    return theta_deg


def drag_to_shear_params(
    px: float,
    py: float,
    cx: float,
    cy: float,
    rx: float,
    ry: float,
    shift: bool,
) -> tuple[float, str, float]:
    """Convert drag inputs to ``(angle_deg, axis, axis_angle_deg)`` for Shear.

    Mirrors Rust's ``drag_to_shear_params`` line for line.
    """
    dx = cx - px
    dy = cy - py

    if shift:
        if abs(dx) >= abs(dy):
            denom = max(abs(py - ry), 1e-9)
            k = dx / denom
            return (math.degrees(math.atan(k)), "horizontal", 0.0)
        denom = max(abs(px - rx), 1e-9)
        k = dy / denom
        return (math.degrees(math.atan(k)), "vertical", 0.0)

    ax = px - rx
    ay = py - ry
    axis_len = max(math.hypot(ax, ay), 1e-9)
    axis_unit_x = ax / axis_len
    axis_unit_y = ay / axis_len
    perp_x = -axis_unit_y
    perp_y = axis_unit_x
    perp_dist = dx * perp_x + dy * perp_y
    k = perp_dist / axis_len
    axis_angle_deg = math.degrees(math.atan2(ay, ax))
    return (math.degrees(math.atan(k)), "custom", axis_angle_deg)
