"""Presses of the Character panel on a part of a text (the reference's arm).

``test_fixtures/character_apply/panel_presses.json``: the panel's store at its
defaults, one press after another on a range or at a caret, and what the text
holds and what the panel shows at the end. Rust and Swift read the same file
through a typing session."""

from __future__ import annotations

import json
import os

import pytest

from workspace_interpreter.character_law import (
    CHARACTER_EDIT_GROUPS,
    CHARACTER_PANEL_FIELDS,
    PIECE_KEYS,
    joined_pieces,
    letter_with_field,
    range_with_field,
    shown_at_caret,
    shown_on_range,
    shown_values,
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
    """The pieces at the end, and what the panel shows of them."""
    text, pieces = {**PLAIN, **case["text"]}, case["pieces"]
    panel, waiting, caret = dict(CHARACTER_PANEL_FIELDS), {}, case.get("caret")

    def shown():
        if "range" in case:
            return shown_on_range(text, pieces, *case["range"])
        if caret is None:
            return shown_values(text)
        return shown_at_caret(text, pieces, caret, waiting)

    for field, *value in case["presses"]:
        if field == "type":
            pieces = _typed(text, pieces, caret, value[0], waiting)
            caret += len(value[0])
            continue
        # A button writes the opposite of what the panel shows.
        panel[field] = value[0] if value else not shown()[field]
        if "range" in case:
            pieces = range_with_field(text, pieces, *case["range"], panel, field)
        else:
            waiting = letter_with_field(
                text, pieces, caret, waiting, panel, field)
    return pieces, shown()


@pytest.mark.parametrize("case", CASES, ids=lambda c: c["name"])
def test_press(case):
    pieces, shown = run(case)
    assert pieces == case.get("expected", case["pieces"])
    want = case.get("shown", {})
    assert {k: shown[k] for k in want} == want


def test_every_field_that_owns_a_setting_is_shown():
    fields = {f for f in CHARACTER_PANEL_FIELDS if CHARACTER_EDIT_GROUPS.get(f)}
    assert set(shown_values(None)) == fields
    whole = [c["shown"] for c in CASES if set(c.get("shown", ())) == fields]
    assert len(whole) >= 5


def test_the_cases_are_not_vacuous():
    assert len(CASES) >= 51
    assert sum("shown" in c for c in CASES) >= 30
    assert {"range", "caret"} <= {k for c in CASES for k in c}
    known = {"content", *PIECE_KEYS.values()}
    for c in CASES:
        assert not ("range" in c and "caret" in c), c["name"]
        assert "expected" in c or "shown" in c, c["name"]
        assert all(set(p) <= known for p in c["pieces"] + c.get("expected", []))


def test_a_press_at_a_caret_waits_for_its_own_group_alone():
    waits = letter_with_field(PLAIN, [{"content": "ab"}], 2, {},
                              {**CHARACTER_PANEL_FIELDS, "underline": True},
                              "underline")
    assert waits == {"text_decoration": ["underline"]}
