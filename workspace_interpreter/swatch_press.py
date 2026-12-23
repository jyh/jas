"""When a `color_swatch` is a button, and when Tab stops on it (row 752).

The law is SCHEMA.md's "A swatch that is pressed"; the cases every app shares
are `test_fixtures/algorithms/swatch_press.json`.
"""

from __future__ import annotations

from .expr import evaluate


def swatch_is_button(node: dict) -> bool:
    """A swatch with a `click` of its own that is no item of a list."""
    if (node.get("bind") or {}).get("selected_in"):
        return False
    # A behavior that names no event answers a click, as every app reads it.
    return any(b.get("event", "click") == "click" for b in node.get("behavior") or [])


def swatch_is_stop(node: dict, scope: dict) -> bool:
    """Whether Tab stops on the swatch: a button that is not disabled now."""
    if not swatch_is_button(node):
        return False
    disabled = (node.get("bind") or {}).get("disabled")
    return not (disabled and evaluate(disabled, scope).to_bool())
