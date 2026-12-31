"""The box with handles: what a press on it takes, and what pulling it does.

The executable meaning of ``specification/BOX.md`` (*Where it lies*, *What a
press takes*, *Pulling*). A box is ``(m, (x, y, w, h))``: a rectangle in its own
coordinates and the six numbers of the transform that carries them to the page.
Points are the page's. A pull is always asked with the box as it was AT THE
PRESS, so that a drag has no memory.

Pinned by ``test_fixtures/box_tool/handles.json``, which the Rust and Swift
ports read too.
"""

from __future__ import annotations

import math

Point = tuple[float, float]
Matrix = tuple[float, float, float, float, float, float]
Box = tuple[Matrix, tuple[float, float, float, float]]

#: Each handle's place on the box, in the order that a tie is settled.
PLACES: dict[str, Point] = {
    "nw": (0.0, 0.0), "ne": (1.0, 0.0), "se": (1.0, 1.0), "sw": (0.0, 1.0),
    "n": (0.5, 0.0), "e": (1.0, 0.5), "s": (0.5, 1.0), "w": (0.0, 0.5),
}

REACH = 8.0          # pixels to a square
TURN_REACH = 24.0    # pixels to a corner, outside the box
LEAST_FOR_MIDDLE = 24.0
LEAST_FOR_ANY = 12.0
NO_SIDE = 1e-9       # a side shorter than this, on the page, is none
SHORTEST = 0.01      # what a pull leaves of a side, on the page
SHORTEST_FRAME = 1.0  # and of a text's frame, in its own coordinates


def _apply(m: Matrix, p: Point) -> Point:
    return (m[0] * p[0] + m[2] * p[1] + m[4], m[1] * p[0] + m[3] * p[1] + m[5])


def _back(m: Matrix, p: Point) -> Point:
    det = m[0] * m[3] - m[1] * m[2]
    x, y = p[0] - m[4], p[1] - m[5]
    return ((m[3] * x - m[2] * y) / det, (m[0] * y - m[1] * x) / det)


def sides(box: Box) -> Point:
    """The lengths of the box's two sides on the page."""
    m, (_, _, w, h) = box
    return (w * math.hypot(m[0], m[1]), h * math.hypot(m[2], m[3]))


def _own(box: Box, name: str) -> Point:
    fx, fy = PLACES[name]
    x, y, w, h = box[1]
    return (x + w * fx, y + h * fy)


def corner(box: Box, name: str) -> Point:
    """Where the handle ``name`` stands on the page."""
    return _apply(box[0], _own(box, name))


def shown(box: Box, zoom: float) -> list[str]:
    """The squares that the box has at this zoom, corners first."""
    w, h = sides(box)
    if max(w, h) * zoom < LEAST_FOR_ANY:
        return []
    if h < NO_SIDE:
        return ["e", "w"]
    if w < NO_SIDE:
        return ["n", "s"]
    out = ["nw", "ne", "se", "sw"]
    if w * zoom >= LEAST_FOR_MIDDLE:
        out += ["n", "s"]
    if h * zoom >= LEAST_FOR_MIDDLE:
        out += ["e", "w"]
    return out


def _in_the_middle(box: Box, name: str, q: Point) -> bool:
    """Whether ``q``, inside the box, is further from the square than a quarter
    of a side that it pulls: a thin shape is still moved by its middle."""
    x, y, w, h = box[1]
    fx, fy = PLACES[name]
    return (fx != 0.5 and abs(q[0] - (x + w * fx)) > w / 4
            or fy != 0.5 and abs(q[1] - (y + h * fy)) > h / 4)


def press(box: Box, p: Point, zoom: float, shift: bool = False) -> str | None:
    """A handle's name, ``turn``, or ``None``: the press goes past the box."""
    names = shown(box, zoom)
    if not names:
        return None
    x, y, w, h = box[1]
    q = _back(box[0], p)
    inside = x <= q[0] <= x + w and y <= q[1] <= y + h
    best: tuple[float, str] | None = None
    for name in names:
        d = math.dist(corner(box, name), p) * zoom
        if d < REACH and (best is None or d < best[0]) and not (inside and _in_the_middle(box, name, q)):
            best = (d, name)
    if best:
        return best[1]
    if shift or inside:
        return None
    near = any(math.dist(corner(box, n), p) * zoom < TURN_REACH for n in ("nw", "ne", "se", "sw"))
    return "turn" if near else None


def pull(box: Box, name: str, start: Point, p: Point, shift: bool = False,
         alt: bool = False, frame: bool = False) -> tuple[float, float, Point]:
    """What pulling the square ``name`` from ``start`` to ``p`` does: the factor
    along each side, and the point that stays, in the box's own coordinates.
    ``frame``: the box is a text's frame, which is never mirrored."""
    m, (x, y, w, h) = box
    fx, fy = PLACES[name]
    # A place in the middle of a side does not pull along that side.
    pulls = (fx != 0.5, fy != 0.5)
    fixed = (0.5, 0.5) if alt else (1.0 - fx, 1.0 - fy)
    at, to = _back(m, start), _back(m, p)
    long = sides(box)
    factor, least = [1.0, 1.0], [0.0, 0.0]
    for i, (side, page) in enumerate(((w, long[0]), (h, long[1]))):
        if page < NO_SIDE:
            continue
        least[i] = min(1.0, SHORTEST_FRAME / side if frame else SHORTEST / page)
        if pulls[i]:
            factor[i] = 1.0 + (to[i] - at[i]) / (((fx, fy)[i] - fixed[i]) * side)
            if frame:
                factor[i] = max(factor[i], least[i])
    if shift:
        if all(pulls):
            size = math.sqrt(abs(factor[0] * factor[1]))
        else:
            size = abs(factor[0] if pulls[0] else factor[1])
        size, short = max(size, max(least)), size < max(least)
        factor = [-size if pulls[i] and factor[i] < 0.0 and not short else size for i in (0, 1)]
    else:
        factor = [f if abs(f) >= low else low for f, low in zip(factor, least)]
    return (factor[0], factor[1], (x + w * fixed[0], y + h * fixed[1]))


def pulled(box: Box, sx: float, sy: float, still: Point) -> Matrix:
    """The factors about ``still`` as a transform of the page."""
    m = box[0]
    if m[1] == 0.0 and m[2] == 0.0:
        cx, cy = _apply(m, still)
        return (sx, 0.0, 0.0, sy, cx - sx * cx, cy - sy * cy)
    det = m[0] * m[3] - m[1] * m[2]
    a = (m[0] * sx * m[3] - m[2] * sy * m[1]) / det
    b = (m[1] * sx * m[3] - m[3] * sy * m[1]) / det
    c = (m[2] * sy * m[0] - m[0] * sx * m[2]) / det
    d = (m[3] * sy * m[0] - m[1] * sx * m[2]) / det
    cx, cy = _apply(m, still)
    return (a, b, c, d, cx - a * cx - c * cy, cy - b * cx - d * cy)


def cursor(box: Box, name: str) -> str:
    """The pointer over a square: the double arrow nearest to the way it pulls."""
    if name == "turn":
        return "rotate"
    m, (fx, fy) = box[0], PLACES[name]
    ux, uy = math.hypot(m[0], m[1]) or 1.0, math.hypot(m[2], m[3]) or 1.0
    # The unit way outward: along one side, or half way between the two.
    kx, ky = (fx * 2.0 - 1.0) / ux, (fy * 2.0 - 1.0) / uy
    angle = math.degrees(math.atan2(m[1] * kx + m[3] * ky, m[0] * kx + m[2] * ky))
    step = math.floor(angle / 45.0 + 0.5) % 4
    return ("ew-resize", "nwse-resize", "ns-resize", "nesw-resize")[step]
