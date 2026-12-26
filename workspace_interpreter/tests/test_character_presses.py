"""Presses of the Character panel on a part of a text (the reference's arm).

``test_fixtures/character_apply/panel_presses.json``: the panel's store at its
defaults, one press after another on a range or at a caret, and what the text
holds at the end. Rust and Swift read the same file through a typing session."""

from __future__ import annotations

import json
import os

import pytest

from workspace_interpreter.character_law import (
    CHARACTER_PANEL_FIELDS,
    PIECE_KEYS,
    joined_pieces,
    letter_with_field,
    range_with_field,
    without_the_texts_own,
)

_FILE = os.path.join(os.path.dirname(__file__), "..", "..", "test_fixtures",
                     "character_apply", "panel_presses.json")
with open(_FILE, encoding="utf-8") as _f:
    CASES = json.load(_f)["cases"]

#: The plain text every case begins from.
PLAIN = {"font_family": "Helvetica", "font_size": 30.0}


def _typed(text, pieces, at, letters, waiting):
    """`letters` typed at `at`: they join a piece, then take what waits."""
    out, left = [], at
    for p in pieces:
        n = len(p["content"])
        if 0 <= left <= n:
            new = without_the_texts_own(text, {**p, **waiting, "content": letters})
            out += [{**p, "content": p["content"][:left]}, new,
                    {**p, "content": p["content"][left:]}]
            left = -1
        else:
            out.append(p)
            left = left - n if left > n else -1
    return joined_pieces(out)


def run(case):
    text, pieces = {**PLAIN, **case["text"]}, case["pieces"]
    panel, waiting, caret = dict(CHARACTER_PANEL_FIELDS), {}, case.get("caret")
    for field, value in case["presses"]:
        if field == "type":
            pieces = _typed(text, pieces, caret, value, waiting)
            caret += len(value)
            continue
        panel[field] = value
        if "range" in case:
            pieces = range_with_field(text, pieces, *case["range"], panel, field)
        else:
            waiting = letter_with_field(
                text, pieces, caret, waiting, panel, field)
    return pieces


@pytest.mark.parametrize("case", CASES, ids=lambda c: c["name"])
def test_press(case):
    assert run(case) == case["expected"]


def test_the_cases_are_not_vacuous():
    assert len(CASES) >= 18
    assert {"range", "caret"} <= {k for c in CASES for k in c}
    known = {"content", *PIECE_KEYS.values()}
    for c in CASES:
        assert ("range" in c) != ("caret" in c), c["name"]
        assert all(set(p) <= known for p in c["pieces"] + c["expected"])


def test_a_press_at_a_caret_waits_for_its_own_group_alone():
    waits = letter_with_field(PLAIN, [{"content": "ab"}], 2, {},
                              {**CHARACTER_PANEL_FIELDS, "underline": True},
                              "underline")
    assert waits == {"text_decoration": ["underline"]}
