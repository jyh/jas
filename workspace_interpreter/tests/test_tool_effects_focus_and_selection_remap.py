"""Shared parity test for Row 902 (`test_fixtures/operations/tool_effects_focus_and_selection_remap.json`):
Path Eraser, Blob Brush paint/erase, and Delete Anchor on a path that disappears
build a PathRemap, remap selection/layer (Path Eraser clears selection), and
write through edit_document_with_remap so open masks/focus track shifted
siblings and undo restores them.

Twin runners:
- Rust: `jas_dioxus/src/cross_language_test.rs::operation_tool_effects_focus_and_selection_remap`
- Swift: `JasSwift/Tests/CrossLanguageTests.swift::operationToolEffectsFocusAndSelectionRemap`
"""

from __future__ import annotations

import json
import os
import sys

_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
_JAS = os.path.join(_ROOT, "jas")
if _JAS not in sys.path:
    sys.path.insert(0, _JAS)

from document.controller import Controller
from document.document import Document, ElementSelection, Selection
from document.model import EditingTarget, Model
from geometry.element import (
    ClosePath,
    Color,
    Fill,
    Group,
    Layer,
    LineTo,
    Mask,
    MoveTo,
    Path as PathElem,
    Rect,
    Stroke,
)
from tools import yaml_tool_effects
from workspace_interpreter import point_buffers
from workspace_interpreter.effects import run_effects
from workspace_interpreter.state_store import StateStore

_FIXTURE = os.path.join(
    _ROOT, "test_fixtures", "operations", "tool_effects_focus_and_selection_remap.json"
)


def _build_mask(item):
    if not item.get("masked"):
        return None
    m_child = Rect(x=0, y=0, width=5, height=5, id=f"m_{item['id']}")
    return Mask(
        subtree=Group(children=(m_child,)),
        clip=True,
        invert=False,
        disabled=False,
        linked=True,
    )


def _build_item(item):
    if item["type"] == "rect":
        return Rect(
            x=float(item["x"]),
            y=float(item.get("y", 0.0)),
            width=10.0,
            height=10.0,
            id=item["id"],
            mask=_build_mask(item),
        )
    if item["type"] == "path":
        cmds = []
        for c in item["d"]:
            if c["cmd"] == "M":
                cmds.append(MoveTo(float(c["x"]), float(c["y"])))
            elif c["cmd"] == "L":
                cmds.append(LineTo(float(c["x"]), float(c["y"])))
            elif c["cmd"] == "Z":
                cmds.append(ClosePath())
        fill = Fill(color=Color.from_hex(item["fill"])) if item.get("fill") else None
        stroke = (
            None if fill is not None else Stroke(color=Color.from_hex("#000000"), width=1.0)
        )
        return PathElem(
            d=tuple(cmds),
            fill=fill,
            stroke=stroke,
            id=item["id"],
            tool_origin=item.get("tool_origin"),
            mask=_build_mask(item),
        )
    raise ValueError(f"unknown item type: {item['type']}")


def _check_expect(model, exp, label):
    if "selection" in exp:
        got_sel = sorted(list(es.path) for es in model.document.selection)
        want_sel = sorted(exp["selection"])
        assert got_sel == want_sel, f"{label}: selection {got_sel} != {want_sel}"
    if "editing_target_mask" in exp:
        want = (
            tuple(exp["editing_target_mask"])
            if exp["editing_target_mask"] is not None
            else None
        )
        got = model.editing_target.mask_path if model.editing_target.is_mask else None
        assert got == want, f"{label}: editing_target_mask {got} != {want}"
    if "mask_isolation" in exp:
        want = (
            tuple(exp["mask_isolation"]) if exp["mask_isolation"] is not None else None
        )
        assert model.mask_isolation_path == want, (
            f"{label}: mask_isolation {model.mask_isolation_path} != {want}"
        )
    if "mask_target_id" in exp:
        mp = model.editing_target.mask_path if model.editing_target.is_mask else None
        assert mp is not None, f"{label}: expected open mask target"
        el = model.document.get_element_opt(mp)
        assert el is not None, f"{label}: mask path {mp} resolves"
        assert getattr(el, "id", None) == exp["mask_target_id"], (
            f"{label}: mask_target_id {getattr(el, 'id', None)} != {exp['mask_target_id']}"
        )


def test_operation_tool_effects_focus_and_selection_remap():
    with open(_FIXTURE, encoding="utf-8") as f:
        data = json.load(f)
    for case in data["cases"]:
        name = case["name"]
        children = tuple(_build_item(item) for item in case["items"])
        sel = Selection(ElementSelection.all(tuple(p)) for p in case["initial_selection"])
        doc = Document(
            layers=(Layer(children=children, name="L1"),),
            selected_layer=0,
            selection=sel,
        )
        model = Model(document=doc)
        ctrl = Controller(model=model)
        init = case["initial_focus"]
        if "editing_target_mask" in init:
            model.editing_target = EditingTarget.mask(tuple(init["editing_target_mask"]))
        if "mask_isolation" in init:
            model.mask_isolation_path = tuple(init["mask_isolation"])

        store = StateStore()
        store.set("fill_color", "#ff0000")
        store.set("blob_brush_size", 10.0)
        store.set("blob_brush_angle", 0.0)
        store.set("blob_brush_roundness", 100.0)
        if "buffer" in case:
            bname = case["buffer"]["name"]
            point_buffers.clear(bname)
            for px, py in case["buffer"]["points"]:
                point_buffers.push(bname, float(px), float(py))

        pe = yaml_tool_effects.build(ctrl)
        model.begin_txn()
        run_effects([case["effect"]], {}, store, platform_effects=pe)
        model.commit_txn()

        _check_expect(model, case["expect_after"], f"{name} [after]")
        model.undo()
        _check_expect(model, case["expect_after_undo"], f"{name} [after undo]")
