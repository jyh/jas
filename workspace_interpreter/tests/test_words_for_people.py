"""What a panel, a dialog or a menu says is written for the person at the app.

Document Setup and two pages of Print told people how far our own work had come
("Phase 6 stores these on disk and round-trips them ..."). A setting that has no
effect yet may say so, in words about the setting.
"""
import json
import os
import re

WORKSPACE = os.path.join(os.path.dirname(__file__), "..", "..", "workspace", "workspace.json")
SAID = {"content", "label", "summary", "tooltip", "placeholder", "title", "message", "hint"}
OURS = re.compile(
    r"(?i)\b(phase \w+|follow-?up|todo|fixme|wired|round-?trips?|pipeline|on disk|stub|unimplemented|deferred|yaml|widget|renderer|body)\b")


def _said(node, key="", where=""):
    if isinstance(node, dict):
        here = node.get("id") or where
        for k, v in node.items():
            yield from _said(v, k, here)
    elif isinstance(node, list):
        for v in node:
            yield from _said(v, key, where)
    elif isinstance(node, str) and key in SAID:
        yield where, node


def test_no_word_of_ours_is_shown_to_people():
    with open(WORKSPACE, encoding="utf-8") as f:
        workspace = json.load(f)
    said = [s for part in ("dialogs", "panels", "menubar", "layout") for s in _said(workspace.get(part, {}))]
    assert len(said) > 500, f"only {len(said)} strings found: the walk is broken"
    ours = [f"{where}: {text}" for where, text in said if OURS.search(text)]
    assert not ours, "\n".join(ours)


def test_the_words_it_looks_for_are_found():
    assert OURS.search("Phase 6 stores these on disk")
    assert OURS.search("that lands in a follow-up")
    assert not OURS.search("They do not change the PDF yet.")


def test_a_unit_is_a_text_beside_its_field():
    """No app draws a field's `suffix`: Rotate's degrees and Scale's percent
    were declared so, and nobody saw them. A unit is a text of its own. The
    fields named here still wait for theirs: a brush option's row has no room
    for one, and the three in the panels move their plans."""
    with open(WORKSPACE, encoding="utf-8") as f:
        workspace = json.load(f)

    def declared(node):
        if isinstance(node, dict):
            if "suffix" in node and "type" in node:
                yield node.get("id")
            for v in node.values():
                yield from declared(v)
        elif isinstance(node, list):
            for v in node:
                yield from declared(v)

    found = set(declared({k: workspace[k] for k in ("dialogs", "panels", "layout")}))
    waiting = {f"{row}_{part}" for row in ("bbo_size", "bbo_angle", "bbo_roundness", "bo_cal_size", "bo_cal_angle", "bo_cal_roundness")
               for part in ("base", "min", "max")} | {"op_opacity", "prop_rotation_input", "prop_shear_input", "prop_opacity_input"}
    assert found == waiting, (sorted(found - waiting), sorted(waiting - found))
