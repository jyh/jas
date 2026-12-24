"""How a number is rounded: a half goes away from zero, as `f64::round` in Rust and
`rounded()` in Swift take it. Python's own `round` takes the even one, so a grey of
30% brightness was 76 here and 77 in the apps."""

from __future__ import annotations

import math


def nearest(v: float, places: int = 0) -> float:
    """`v` to so many places, and never a negative zero."""
    k = 10.0 ** places
    a = abs(v) * k
    below = math.floor(a)
    return math.copysign((below + (a - below >= 0.5)) / k, v) + 0.0


def whole(v: float) -> int:
    """The whole number nearest to `v`."""
    return int(nearest(v))
