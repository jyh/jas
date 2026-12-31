"""The box with handles (``workspace_interpreter/box_handles.py``,
``specification/BOX.md``): the shared corpus that Rust and Swift read too, the
page's own examples, and what holds for every box and every pull.
"""

from __future__ import annotations

import json
import math
import random
from pathlib import Path

import pytest

from workspace_interpreter.box_handles import PLACES, _apply, corner, cursor, press, pull, pulled, shown

CORPUS = json.loads((Path(__file__).resolve().parents[2]
                     / "test_fixtures" / "box_tool" / "handles.json").read_text(encoding="utf-8"))
PLAIN = ((1, 0, 0, 1, 0, 0), (0, 0, 100, 50))
TURNED = ((0.8, 0.6, -0.6, 0.8, 200, 100), (0, 0, 100, 50))


def _box(name):
    m, r = CORPUS["boxes"][name]
    return tuple(m), tuple(r)


def _near(got, want) -> bool:
    return len(got) == len(want) and all(abs(a - b) <= 1e-6 for a, b in zip(got, want))


@pytest.mark.parametrize("case", CORPUS["shown"], ids=lambda c: f"{c['box']} at {c['zoom']}")
def test_the_squares_stand_where_the_corpus_says(case):
    box = _box(case["box"])
    names = shown(box, case["zoom"])
    assert set(names) == set(case["expected"])
    assert all(_near(corner(box, n), case["expected"][n]) for n in names)
    assert {n: cursor(box, n) for n in names} == case["cursors"]


@pytest.mark.parametrize("case", CORPUS["presses"], ids=lambda c: c["name"])
def test_a_press_takes_what_the_corpus_says(case):
    assert press(_box(case["box"]), tuple(case["pointer"]), case["zoom"], case["shift"]) == case["expected"]


@pytest.mark.parametrize("case", CORPUS["pulls"], ids=lambda c: c["name"])
def test_a_pull_does_what_the_corpus_says(case):
    box = _box(case["box"])
    sx, sy, still = pull(box, case["handle"], tuple(case["start"]), tuple(case["pointer"]),
                         case["shift"], case["alt"], case["frame"])
    want = case["expected"]
    assert _near((sx, sy, *still), (want["sx"], want["sy"], *want["still"]))
    assert _near(pulled(box, sx, sy, still), want["matrix"])


def test_the_examples_of_the_page():
    assert [corner(TURNED, n) for n in ("nw", "ne", "se", "sw")] == [(200, 100), (280, 160), (250, 200), (170, 140)]
    assert pull(PLAIN, "se", (100, 50), (150, 60)) == (1.5, 1.2, (0, 0))
    assert pull(PLAIN, "se", (100, 50), (150, 60), shift=True)[0] == pytest.approx(1.341641, abs=1e-6)
    # With Alt the box goes from -50, -10 and is 200 by 70.
    m = pulled(PLAIN, *pull(PLAIN, "se", (100, 50), (150, 60), alt=True))
    assert (_apply(m, (0, 0)), _apply(m, (100, 50))) == (pytest.approx((-50, -10)), pytest.approx((150, 60)))
    m = pulled(PLAIN, *pull(PLAIN, "e", (100, 25), (-40, 25)))
    assert _apply(m, (100, 0)) == pytest.approx((-40, 0))
    # The turned rectangle gets 150 long, and its first corner stays.
    m = pulled(TURNED, *pull(TURNED, "e", (265, 180), (305, 210)))
    assert _apply(m, (200, 100)) == pytest.approx((200, 100))
    assert math.dist(_apply(m, (200, 100)), _apply(m, (280, 160))) == pytest.approx(150)


def test_the_square_follows_the_hand_and_the_opposite_one_stays():
    r = random.Random(11)
    for _ in range(400):
        a, sx, sy = r.uniform(-3, 3), r.uniform(.2, 4), r.uniform(.2, 4) * r.choice((1, -1))
        box = ((sx * math.cos(a), sx * math.sin(a), -sy * math.sin(a), sy * math.cos(a), r.uniform(-90, 90), r.uniform(-90, 90)),
               (r.uniform(-50, 50), r.uniform(-50, 50), r.uniform(5, 300), r.uniform(5, 300)))
        for name, (fx, fy) in PLACES.items():
            at = corner(box, name)
            to = (at[0] + r.uniform(-80, 80), at[1] + r.uniform(-80, 80))
            stays = next(n for n, p in PLACES.items() if p == (1 - fx, 1 - fy))
            m = pulled(box, *pull(box, name, at, to))
            assert _near(_apply(m, corner(box, stays)), corner(box, stays))
            if 0.5 not in (fx, fy):
                assert _near(_apply(m, at), to), name
            # Pulled back to where it was, nothing has changed.
            assert _near(pulled(box, *pull(box, name, at, at)), (1, 0, 0, 1, 0, 0))
