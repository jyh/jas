"""Row 752: the shared cases of a pressed swatch, and the bundle under the law."""

import json
from pathlib import Path

import pytest

from workspace_interpreter.loader import load_workspace
from workspace_interpreter.swatch_press import swatch_is_button, swatch_is_stop

ROOT = Path(__file__).resolve().parents[2]
CASES = json.loads((ROOT / "test_fixtures/algorithms/swatch_press.json").read_text(encoding="utf-8"))["cases"]


def test_the_cases_are_all_here():
    assert len(CASES) >= 10
    assert {(c["button"], c["stop"]) for c in CASES} == {(False, False), (True, False), (True, True)}


@pytest.mark.parametrize("case", CASES, ids=lambda c: c["name"])
def test_a_case(case):
    assert swatch_is_button(case["node"]) is case["button"]
    assert swatch_is_stop(case["node"], case["scope"]) is case["stop"]


def _swatches(node):
    if isinstance(node, dict):
        if node.get("type") == "color_swatch":
            yield node
        for v in node.values():
            yield from _swatches(v)
    elif isinstance(node, list):
        for v in node:
            yield from _swatches(v)


def test_a_click_with_a_condition_says_when_it_is_disabled():
    """A click that a condition can refuse is a Tab stop that does nothing,
    unless the swatch says so with `bind.disabled`."""
    ws = load_workspace((ROOT / "workspace").as_posix())
    asked = 0
    for s in _swatches([ws["panels"], ws["dialogs"]]):
        conditions = [b["condition"] for b in s.get("behavior") or [] if b.get("event", "click") == "click" and b.get("condition")]
        if not conditions:
            continue
        asked += 1
        disabled = (s.get("bind") or {}).get("disabled")
        assert disabled, f"{s.get('id')}: its click has the condition {conditions}, and no bind.disabled"
        for slot in ("#ff0000", None):
            scope = {"active_document": {"recent_colors": [slot] * 10}}
            assert swatch_is_stop(s, scope) is (slot is not None), s.get("id")
    assert asked >= 20
