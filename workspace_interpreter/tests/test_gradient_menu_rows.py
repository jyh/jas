"""Which rows of the Gradient panel's menu can be pressed (reference arm, row 793).

``test_fixtures/gradient_stop/menu_rows.json``: each case says what the panel
shows (``shows``) and the rows, of the three that change the stops, that can be
pressed (``enabled``). This arm goes from the one to the other by the menu's own
YAML. That the panel shows it for the drawing in ``svg``, and that the menu asks
what is shown, is asked in each app (``cross_language_test.rs``, ``ffi.rs``,
``GradientStopCorpusTests.swift``).
"""

import json
import os

import pytest

from workspace_interpreter.loader import load_workspace
from workspace_interpreter.menu_state import menu_state

_ROOT = os.path.join(os.path.dirname(__file__), "..", "..")
ROWS = ("gradient_reverse", "gradient_distribute_stops", "gradient_reset_midpoints")

with open(os.path.join(_ROOT, "test_fixtures", "gradient_stop", "menu_rows.json"), encoding="utf-8") as _f:
    VECTORS = json.load(_f)["vectors"]


def test_every_row_is_asked_both_ways():
    for row in ROWS:
        assert {row in v["enabled"] for v in VECTORS} == {True, False}, row


@pytest.mark.parametrize("case", VECTORS, ids=lambda c: c["name"])
def test_the_rows_go_by_what_the_panel_shows(case):
    menu = load_workspace(os.path.join(_ROOT, "workspace"))["panels"]["gradient_panel_content"]["menu"]
    shows = case["shows"]
    ctx = {"panel": {**shows, "stops": [{}] * shows["stops"]},
           "active_document": {"has_selection": bool(case["select"])}}
    rows = menu_state([{"items": menu}], ctx)
    assert [r["action"] for r in rows if r["enabled"] and r["action"] in ROWS] == case["enabled"]
