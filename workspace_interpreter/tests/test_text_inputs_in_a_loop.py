"""Row 722: the web finds a text box again by a tag, and a box in a `foreach`
is told from the next row's by the `ab` or `node` its row is of
(`text_input_scope_tag`, jas_dioxus/src/interpreter/renderer.rs). A loop of
another name would give every row one tag, and the first row's box would take
the values of all the others. A box with no bound value is never written to.
"""

from __future__ import annotations

import os

from workspace_interpreter.loader import load_workspace

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
TOLD_APART = {"ab", "node"}


def text_inputs(node, loops=()):
    """Every `text_input` under `node`, with the names of the loops around it."""
    if isinstance(node, dict):
        loop = node.get("foreach")
        if isinstance(loop, dict):
            loops = (*loops, loop.get("as"))
        if node.get("type") == "text_input":
            yield node.get("id"), (node.get("bind") or {}).get("value"), loops
        for value in node.values():
            yield from text_inputs(value, loops)
    elif isinstance(node, list):
        for value in node:
            yield from text_inputs(value, loops)


def test_every_text_input_in_a_loop_is_told_from_the_next_row():
    found = list(text_inputs(load_workspace(os.path.join(ROOT, "workspace"))))
    in_loops = {id_: loops for id_, _, loops in found if loops}
    assert len(found) >= 20, "the walk found too few boxes to say anything"
    assert set(in_loops) >= {"ap_name_edit", "lp_name_edit"}
    assert {i: l for i, l in in_loops.items() if not TOLD_APART & set(l)} == {}


def test_the_walk_sees_a_loop_of_another_name():
    row = {"foreach": {"source": "x", "as": "stop"},
           "do": {"type": "text_input", "id": "t", "bind": {"value": "stop.v"}}}
    assert list(text_inputs({"content": [row]})) == [("t", "stop.v", ("stop",))]
