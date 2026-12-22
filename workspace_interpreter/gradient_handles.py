"""The Gradient tool's handles: where they stand, and what a drag of one writes.

The executable meaning of ``transcripts/GRADIENT_TOOL.md`` (*Handles*, *A drag
that is not on a handle*). A gradient is laid out on its element's own box, so
everything here is in that box's space: a caller maps the pointer back through
the element's transforms first, and the handles forward after.

A gradient is the document's object (``{type, angle, radius, aspect_ratio,
center_x, ...}``), a box is ``(x, y, w, h)``. Nothing is written in place: a
drag answers the fields that it sets, and ``None`` for a field that goes. It is
always asked with the gradient as it was AT THE PRESS, so that a drag has no
memory: a pointer that comes back finds what was there.

Pinned by ``test_fixtures/algorithms/gradient_handles.json``, which the Rust
and Swift ports read too.
"""

from __future__ import annotations

import math
from typing import Any

Point = tuple[float, float]
Box = tuple[float, float, float, float]

#: The handles in the order that a tie is settled, first wins.
ORDER = ("focus", "first", "second", "center", "end", "start")

#: A radial's percents, as the panel's fields are bounded.
_LEAST, _MOST = 1.0, 1000.0

#: Shorter than this the pointer has no direction.
_NO_LENGTH = 1e-9


def _num(gradient: dict, key: str, default: float) -> float:
    v = gradient.get(key)
    return float(v) if isinstance(v, (int, float)) and not isinstance(v, bool) else default


def _round(v: float, places: int) -> float:
    """Half away from zero, as the ports round; and never a negative zero."""
    k = 10.0 ** places
    return math.copysign(math.floor(abs(v) * k + 0.5) / k, v) + 0.0


def _angle_to(origin: Point, p: Point, shift: bool) -> float | None:
    """The counter-clockwise angle of ``p`` about ``origin``, in (-180, 180]."""
    dx, dy = p[0] - origin[0], origin[1] - p[1]
    if math.hypot(dx, dy) < _NO_LENGTH:
        return None
    a = math.degrees(math.atan2(dy, dx))
    if shift:
        a = _round(a / 45.0, 0) * 45.0
    a = _round(a, 1)
    return 180.0 if a == -180.0 else a


def _toward(angle: float) -> Point:
    """The unit step at ``angle``, on a page whose y grows downward."""
    r = math.radians(angle)
    return (math.cos(r), -math.sin(r))


def _percent(v: float) -> float:
    return _round(min(_MOST, max(_LEAST, v)), 1)


def _fraction(at: float, start: float, side: float) -> float:
    return _round((at - start) / side, 4) if side > 0.0 else 0.5


def _own_focus(gradient: dict) -> bool:
    return gradient.get("focus_x") is not None or gradient.get("focus_y") is not None


def _center(gradient: dict, box: Box) -> Point:
    x, y, w, h = box
    return (x + w * _num(gradient, "center_x", 0.5), y + h * _num(gradient, "center_y", 0.5))


def _focus(gradient: dict, box: Box) -> Point:
    x, y, w, h = box
    return (x + w * _num(gradient, "focus_x", _num(gradient, "center_x", 0.5)),
            y + h * _num(gradient, "focus_y", _num(gradient, "center_y", 0.5)))


def handles(gradient: dict, box: Box) -> dict[str, Point]:
    """Each handle's place. None for a gradient that has none (freeform)."""
    x, y, w, h = box
    if gradient.get("type", "linear") == "linear":
        mid, half = (x + w / 2.0, y + h / 2.0), math.hypot(w, h) / 2.0
        ux, uy = _toward(_num(gradient, "angle", 0.0))
        return {"start": (mid[0] - ux * half, mid[1] - uy * half),
                "end": (mid[0] + ux * half, mid[1] + uy * half)}
    if gradient.get("type") != "radial":
        return {}
    c, angle = _center(gradient, box), _num(gradient, "angle", 0.0)
    first = max(w, h) / 2.0 * _num(gradient, "radius", 100.0) / 100.0
    second = first * _num(gradient, "aspect_ratio", 100.0) / 100.0
    ux, uy = _toward(angle)
    vx, vy = _toward(angle + 90.0)
    out = {"center": c, "first": (c[0] + ux * first, c[1] + uy * first),
           "second": (c[0] + vx * second, c[1] + vy * second)}
    if _own_focus(gradient):
        out["focus"] = _focus(gradient, box)
    return out


def _held(origin: Point, p: Point, shift: bool) -> Point:
    """``p``; with ``shift`` on the nearer of the two lines through ``origin``."""
    if not shift:
        return p
    dx, dy = abs(p[0] - origin[0]), abs(p[1] - origin[1])
    return (p[0], origin[1]) if dx >= dy else (origin[0], p[1])


def drag(gradient: dict, box: Box, handle: str, press: Point, p: Point,
         shift: bool = False, near: float = 0.0) -> dict[str, Any]:
    """The fields that a drag of ``handle`` from ``press`` to ``p`` sets on
    ``gradient``, the one at the press. A focus within ``near`` of the centre
    goes back to it. Empty when nothing is to be written."""
    x, y, w, h = box
    if p == press:
        return {}
    kind = gradient.get("type", "linear")
    if kind == "linear" and handle in ("start", "end"):
        a = _angle_to((x + w / 2.0, y + h / 2.0), p, shift)
        if a is None:
            return {}
        if handle == "start":
            a = a - 180.0 if a > 0.0 else a + 180.0
        return {"angle": _round(a, 1)}
    if kind != "radial":
        return {}
    c = _center(gradient, box)
    if handle == "center":
        at = handles(gradient, box)["center"]
        to = _held(at, (at[0] + p[0] - press[0], at[1] + p[1] - press[1]), shift)
        out: dict[str, Any] = {"center_x": _fraction(to[0], x, w), "center_y": _fraction(to[1], y, h)}
        if _own_focus(gradient):
            f = _focus(gradient, box)
            out["focus_x"] = _fraction(f[0] + to[0] - at[0], x, w)
            out["focus_y"] = _fraction(f[1] + to[1] - at[1], y, h)
        return out
    if handle == "focus":
        at = _focus(gradient, box)
        to = _held(at, (at[0] + p[0] - press[0], at[1] + p[1] - press[1]), shift)
        if math.hypot(to[0] - c[0], to[1] - c[1]) <= near:
            return {"focus_x": None, "focus_y": None}
        return {"focus_x": _fraction(to[0], x, w), "focus_y": _fraction(to[1], y, h)}
    if handle == "first":
        a = _angle_to(c, p, shift)
        longer = max(w, h) / 2.0
        if a is None or longer <= 0.0:
            return {}
        return {"radius": _percent(math.hypot(p[0] - c[0], p[1] - c[1]) / longer * 100.0), "angle": a}
    if handle == "second":
        first = max(w, h) / 2.0 * _num(gradient, "radius", 100.0) / 100.0
        if first <= 0.0:
            return {}
        vx, vy = _toward(_num(gradient, "angle", 0.0) + 90.0)
        along = abs((p[0] - c[0]) * vx + (p[1] - c[1]) * vy)
        return {"aspect_ratio": _percent(along / first * 100.0)}
    return {}


def anew(gradient: dict, box: Box, press: Point, p: Point, shift: bool = False) -> dict[str, Any]:
    """The fields that a drag which began on no handle sets."""
    x, y, w, h = box
    a = _angle_to(press, p, shift)
    kind = gradient.get("type", "linear")
    if a is None or kind not in ("linear", "radial"):
        return {}
    if kind == "linear":
        return {"angle": a}
    longer = max(w, h) / 2.0
    if longer <= 0.0:
        return {}
    return {"center_x": _fraction(press[0], x, w), "center_y": _fraction(press[1], y, h),
            "focus_x": None, "focus_y": None, "angle": a,
            "radius": _percent(math.hypot(p[0] - press[0], p[1] - press[1]) / longer * 100.0)}


def hit(places: dict[str, Point], p: Point, reach: float, alt: bool = False) -> str | None:
    """The handle under ``p``, of ``places`` in the space that ``reach`` is
    measured in. The nearest; of two at one distance the first in ``ORDER``.
    With ``alt`` a press on the centre takes the focus that stands there."""
    best, at = None, reach
    for name in ORDER:
        if name not in places:
            continue
        d = math.hypot(places[name][0] - p[0], places[name][1] - p[1])
        if d < at or (best is None and d <= at):
            best, at = name, d
    return "focus" if best == "center" and alt and "focus" not in places else best
