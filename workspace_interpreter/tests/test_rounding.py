"""Rounding as the apps round (`rounding.py`)."""

import math

import pytest

from workspace_interpreter.rounding import nearest, whole


@pytest.mark.parametrize("v, places, want", [
    (2.5, 0, 3.0), (3.5, 0, 4.0), (-2.5, 0, -3.0), (2.4, 0, 2.0), (-2.6, 0, -3.0),
    (0.125, 2, 0.13), (-0.125, 2, -0.13), (1234.5678, 1, 1234.6),
    # The number just under a half: adding a half to it gives 1 in floating point.
    (0.49999999999999994, 0, 0.0),
])
def test_a_half_goes_away_from_zero(v, places, want):
    assert nearest(v, places) == want


def test_no_negative_zero():
    assert math.copysign(1, nearest(-0.2)) == 1


def test_whole_is_an_int():
    assert whole(76.5) == 77 and isinstance(whole(76.5), int)
