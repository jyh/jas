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
    were declared so, and nobody saw them. Every unit is a text of its own
    beside its field, so no widget in dialogs, panels or layout declares
    `suffix`."""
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
    assert found == set(), sorted(found)


def test_every_unit_text_fits_beside_its_field():
    """The 22 fields that used to declare `suffix` (variation_widget in
    brush_options and blob_brush_tool_options, plus Opacity and Properties
    panels) now carry visible unit text beside each field without overlap."""
    from workspace_interpreter.panel_layout import layout_panel

    with open(WORKSPACE, encoding="utf-8") as f:
        workspace = json.load(f)

    def _layout_nodes(root_holder, avail_w, ctx):
        out = []
        for r in layout_panel(root_holder, avail_w, 800, ctx):
            node = root_holder["content"]
            for i in r["path"]:
                node = node["children"][i]
            out.append((r["path"], node, r["rect"]))
        return out

    def _next_sibling(nodes, field_id):
        by_path = {tuple(p): (n, rect) for p, n, rect in nodes}
        matches = [(p, n, rect) for p, n, rect in nodes if n.get("id") == field_id]
        assert len(matches) == 1, f"expected 1 {field_id}, got {len(matches)}"
        path, _, rect = matches[0]
        sib_path = (*path[:-1], path[-1] + 1)
        assert sib_path in by_path, f"no sibling after {field_id} at {sib_path}"
        sib_node, sib_rect = by_path[sib_path]
        return rect, sib_node, sib_rect

    # 1. Brush Options and Blob Brush Tool Options (variation_widget):
    #    base unit always visible; min/max "%" hidden in fixed, visible in random.
    dialog_specs = [
        ("brush_options", [("bo_cal_angle", "°"), ("bo_cal_roundness", "%"), ("bo_cal_size", "pt")]),
        ("blob_brush_tool_options", [("bbo_size", "pt"), ("bbo_angle", "°"), ("bbo_roundness", "%")]),
    ]
    for did, rows in dialog_specs:
        dialog = workspace["dialogs"][did]
        w = dialog["width"]
        for mode in ("fixed", "random"):
            ctx = {
                "dialog": {
                    "brush_type": "calligraphic",
                    "size_variation_mode": mode,
                    "angle_variation_mode": mode,
                    "roundness_variation_mode": mode,
                },
                "state": {"stroke_brush": None},
            }
            nodes = _layout_nodes(dialog, w, ctx)
            ids = {n.get("id") for _, n, _ in nodes if n.get("id")}
            for prefix, unit in rows:
                f_rect, u_node, u_rect = _next_sibling(nodes, f"{prefix}_base")
                assert u_node.get("type") == "text" and u_node.get("content") == unit, (did, prefix, u_node)
                assert f_rect["x"] + f_rect["w"] <= u_rect["x"], (did, prefix, f_rect, u_rect)
                assert u_rect["x"] + u_rect["w"] <= w, (did, prefix, u_rect, w)
                if mode == "fixed":
                    assert f"{prefix}_min" not in ids and f"{prefix}_max" not in ids
                    # No stray "%" text in fixed mode on angle/size rows (roundness base unit is "%").
                    if unit != "%":
                        row_prefix = tuple([p for p, n, _ in nodes if n.get("id") == f"{prefix}_base"][0][:-1])
                        row_texts = [n.get("content") for p, n, _ in nodes if tuple(p[:-1]) == row_prefix and n.get("type") == "text"]
                        assert "%" not in row_texts, (did, prefix, row_texts)
                else:
                    for part in ("min", "max"):
                        p_rect, pct_node, pct_rect = _next_sibling(nodes, f"{prefix}_{part}")
                        assert pct_node.get("type") == "text" and pct_node.get("content") == "%", (did, prefix, part, pct_node)
                        assert p_rect["x"] + p_rect["w"] <= pct_rect["x"], (did, prefix, part, p_rect, pct_rect)
                        assert pct_rect["x"] + pct_rect["w"] <= w, (did, prefix, part, pct_rect, w)

    # 2. Properties panel (228px dock width).
    props = workspace["panels"]["properties_panel_content"]
    p_nodes = _layout_nodes(props, 228, {})
    for fid, unit in (("prop_rotation_input", "°"), ("prop_shear_input", "°"), ("prop_opacity_input", "%")):
        f_rect, u_node, u_rect = _next_sibling(p_nodes, fid)
        assert u_node.get("type") == "text" and u_node.get("content") == unit, (fid, u_node)
        assert f_rect["x"] + f_rect["w"] <= u_rect["x"], (fid, f_rect, u_rect)
        assert u_rect["x"] + u_rect["w"] <= 224, (fid, u_rect)

    # 3. Opacity panel (228px dock width).
    op = workspace["panels"]["opacity_panel_content"]
    o_nodes = _layout_nodes(op, 228, {})
    f_rect, u_node, u_rect = _next_sibling(o_nodes, "op_opacity")
    assert u_node.get("type") == "text" and u_node.get("content") == "%", u_node
    assert f_rect["x"] + f_rect["w"] <= u_rect["x"], (f_rect, u_rect)
    assert u_rect["x"] + u_rect["w"] <= 224, u_rect
