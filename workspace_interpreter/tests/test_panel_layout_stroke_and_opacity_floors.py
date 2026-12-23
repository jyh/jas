"""STATUS-jas row 656: a panel's words stand whole in their places.

The planner measures text by a stub, ten units a letter (see
``test_panel_layout_magic_wand_floor.py``), so a row can be over-subscribed in
the plan and not on the screen; its proportional shrink then takes from every
cell alike. At the dock's 228 the Stroke panel's arrowhead row gave its label 56
of the 64 that it declares, and the Mac read ``Arrowhea...``; the Opacity
panel's first row gave its mode menu 81, where "Color Dodge" does not fit, and
the word "Opacity:" 70, of which it uses 48. Each cell that has a least width
declares it.
"""

import json
import pathlib

from workspace_interpreter.panel_layout import layout_panel

PANEL_W = 228
ARROWHEADS_ON_THE_MAC = 58  # 57.4 points at the label's size of 10
OPACITY_ON_THE_MAC = 48  # 47.3 points at its size of 12
COLOR_DODGE_ON_THE_MAC = 99  # its words at 11 points, a panel menu's edges and arrow
NONE_ON_THE_MAC = 61  # the same, for what an arrowhead menu shows at first


def _leaves(pid):
    path = pathlib.Path(__file__).resolve().parents[2] / "workspace" / "workspace.json"
    panel = json.loads(path.read_text(encoding="utf-8"))["panels"][pid]
    out = {}
    for r in layout_panel(panel, PANEL_W, 600, {}):
        node = panel["content"]
        for i in r["path"]:
            node = node["children"][i]
        key = node.get("id") or node.get("content")
        if key:
            out[key] = r["rect"]
    return out


def test_the_stroke_panels_lower_labels_make_one_column():
    at = _leaves("stroke_panel_content")
    labels = [at[k] for k in ("Arrowheads", "Scale", "Align", "Profile")]
    assert {(r["x"], r["w"]) for r in labels} == {(4, 64)}, labels
    assert at["Arrowheads"]["w"] >= ARROWHEADS_ON_THE_MAC
    assert {at[k]["x"] for k in ("stk_start_arrowhead", "stk_start_arrowhead_scale")} == {72}


def test_the_stroke_panels_small_buttons_keep_their_size():
    at = _leaves("stroke_panel_content")
    for k in ("stk_swap_arrowheads", "stk_link_arrowhead_scale"):
        assert (at[k]["w"], at[k]["h"]) == (16, 16), (k, at[k])
        assert at[k]["x"] + at[k]["w"] == PANEL_W - 4, (k, at[k])
    # The two menus share what is left, alike.
    for a, b in (("stk_start_arrowhead", "stk_end_arrowhead"),
                 ("stk_start_arrowhead_scale", "stk_end_arrowhead_scale")):
        assert at[a]["w"] == at[b]["w"] >= NONE_ON_THE_MAC and at[a]["x"] + at[a]["w"] < at[b]["x"], (at[a], at[b])


def test_the_opacity_panels_mode_menu_has_the_room_that_its_label_does_not_use():
    at = _leaves("opacity_panel_content")
    assert at["op_mode"]["w"] >= COLOR_DODGE_ON_THE_MAC
    assert at["op_mode"]["x"] + at["op_mode"]["w"] <= PANEL_W - 4
    row = [at["Opacity:"], at["op_opacity"], at["%"], at["op_disclosure"]]
    assert at["Opacity:"]["w"] >= OPACITY_ON_THE_MAC
    assert at["op_opacity"]["w"] >= 45  # what every port gives a number field
    assert at["%"]["w"] >= 10
    assert at["op_disclosure"]["w"] == 24  # an icon button's own width
    for item in row:
        assert at["op_mode"]["y"] + at["op_mode"]["h"] <= item["y"], (at["op_mode"], item)
    for left, right in zip(row, row[1:]):
        assert left["x"] + left["w"] <= right["x"], row
    assert row[-1]["x"] + row[-1]["w"] <= PANEL_W - 4
