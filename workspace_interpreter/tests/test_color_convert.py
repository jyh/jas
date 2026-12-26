"""Shared corpus ``test_fixtures/algorithms/color_convert.json`` in the reference.

Reads the three primitives that live in ``workspace_interpreter.color_util``
(``rgb_to_hsb``, ``hsb_to_rgb``, ``rgb_to_cmyk``) against their exact goldens.
``panel_channels`` has no function in the live reference (only in the frozen
Qt app ``jas/jas_app.py`` and the two native ports) and is asserted as the
sole skipped function so no newly added function is ever dropped silently.
"""

import json
import os

from workspace_interpreter import color_util

FIXTURE = os.path.join(
    os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))),
    "test_fixtures", "algorithms", "color_convert.json",
)


def test_shared_color_convert_corpus():
    with open(FIXTURE, encoding="utf-8") as fh:
        raw = json.load(fh)
    vectors = raw if isinstance(raw, list) else raw["vectors"]
    vectors = [v for v in vectors if not v.get("_skip", False)]

    checked = 0
    skipped_panel_channels = 0
    for tc in vectors:
        fn = tc["function"]
        if fn == "rgb_to_hsb":
            got = list(color_util.rgb_to_hsb(*tc["rgb"]))
        elif fn == "hsb_to_rgb":
            got = list(color_util.hsb_to_rgb(*tc["hsb"]))
        elif fn == "rgb_to_cmyk":
            got = list(color_util.rgb_to_cmyk(*tc["rgb"]))
        elif fn == "panel_channels":
            skipped_panel_channels += 1
            continue
        else:
            raise AssertionError(f"Unknown color_convert function: {fn}")
        assert got == tc["expected"], f"{tc['name']}: got {got!r}, expected {tc['expected']!r}"
        checked += 1

    assert checked >= 42, f"expected >= 42 vectors, checked {checked}"
    assert skipped_panel_channels >= 16, (
        f"expected >= 16 panel_channels vectors, saw {skipped_panel_channels}"
    )
