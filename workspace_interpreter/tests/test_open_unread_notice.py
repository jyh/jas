"""Shared open-unread-notice corpus (``test_fixtures/svg_open_notice/unread_parts.json``)
against the Python reference SVG reader and workspace dialog spec (row 552).

Rust reads the same file in
``jas_dioxus/src/geometry/svg.rs::svg_open_unread_notice_corpus``
and Swift in
``JasSwift/Tests/Geometry/SvgTests.swift::svgOpenUnreadNoticeCorpus``.
"""

from __future__ import annotations

import json
import os

from workspace_interpreter.expr import evaluate, evaluate_text
from workspace_interpreter.loader import load_workspace
from workspace_interpreter.state_store import _op_layer_on_path

_op_layer_on_path()

import geometry.svg as svg_mod

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
FIXTURE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_open_notice", "unread_parts.json")


def _open_dialog_state(ws: dict, dialog_id: str, params: dict) -> dict:
    spec = ws["dialogs"][dialog_id]
    state = {}
    for k, defn in (spec.get("state") or {}).items():
        state[k] = defn.get("default") if isinstance(defn, dict) else defn
    resolved_params = {}
    for k, pdef in (spec.get("params") or {}).items():
        if k in params:
            resolved_params[k] = params[k]
        elif isinstance(pdef, dict) and "default" in pdef:
            resolved_params[k] = pdef["default"]
    init_map = spec.get("init") or {}
    # Two-pass init matching Rust/Swift
    deferred = []
    for k, expr_str in init_map.items():
        if "dialog." in expr_str:
            deferred.append((k, expr_str))
        else:
            ctx = {"state": {}, "dialog": dict(state), "param": dict(resolved_params)}
            state[k] = evaluate(expr_str, ctx).value
    for k, expr_str in deferred:
        ctx = {"state": {}, "dialog": dict(state), "param": dict(resolved_params)}
        state[k] = evaluate(expr_str, ctx).value
    return {"spec": spec, "state": state, "params": resolved_params}


def test_open_unread_notice_corpus():
    ws = load_workspace(os.path.join(REPO_ROOT, "workspace"))
    assert "open_unread_notice" in ws["dialogs"], "missing workspace/dialogs/open_unread_notice.yaml"
    spec = ws["dialogs"]["open_unread_notice"]
    assert spec["summary"] == "Some Parts Were Left Out"

    with open(FIXTURE_PATH, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) >= 14

    unread_fn = getattr(svg_mod, "svg_unread_parts", None)
    assert unread_fn is not None, "jas/geometry/svg.py missing svg_unread_parts"

    text_nodes = [c for c in spec["content"]["children"] if c.get("type") == "text"]
    assert len(text_nodes) == 2, f"expected 2 text lines in dialog, got {len(text_nodes)}"

    for case in cases:
        name = case["name"]
        kinds = unread_fn(case["svg"])
        assert kinds == case["expected_kinds"], f"{name}: got kinds={kinds}, expected {case['expected_kinds']}"
        if not kinds:
            assert case["expected_sentence"] is None
            continue
        params = {k: True for k in kinds}
        params["can_overwrite"] = case["can_overwrite"]
        dlg = _open_dialog_state(ws, "open_unread_notice", params)
        ctx = {"state": {}, "dialog": dlg["state"], "param": dlg["params"]}
        line1 = evaluate_text(text_nodes[0]["content"], ctx)
        assert line1 == case["expected_sentence"], f"{name}: line1={line1!r}, expected {case['expected_sentence']!r}"
        vis2 = bool(evaluate(text_nodes[1]["bind"]["visible"], ctx).value)
        assert vis2 == case["expected_overwrite_visible"], f"{name}: overwrite visible={vis2}"
        line2 = evaluate_text(text_nodes[1]["content"], ctx)
        assert line2 == "If you save over it, they will be gone."
