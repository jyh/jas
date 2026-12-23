"""Row 729: Save Workspace As dialog warns on overwrite and refuses trimmed,
case-insensitive "Workspace" (and whitespace-only names).
"""

from __future__ import annotations

import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
if ROOT not in sys.path:
    sys.path.insert(0, ROOT)

from workspace_interpreter.expr import evaluate  # noqa: E402
from workspace_interpreter.loader import load_workspace  # noqa: E402


def _find_widget(node: dict, widget_id: str) -> dict | None:
    if isinstance(node, dict):
        if node.get("id") == widget_id:
            return node
        for child in node.get("children", []):
            found = _find_widget(child, widget_id)
            if found is not None:
                return found
    return None


def _eval_bool(expr: str, ctx: dict) -> bool:
    return evaluate(expr, ctx).to_bool()


def _eval_str(expr: str, ctx: dict) -> str:
    val = evaluate(expr, ctx)
    return str(val.value) if val.value is not None else ""


def test_workspace_save_as_overwrite_warning_and_reserved_name():
    ws = load_workspace(os.path.join(ROOT, "workspace"))
    dlg = ws["dialogs"]["workspace_save_as"]
    content = dlg["content"]

    reserved_warn = _find_widget(content, "ws_name_warning")
    overwrite_warn = _find_widget(content, "ws_overwrite_warning")
    save_btn = _find_widget(content, "ws_save")

    assert reserved_warn is not None, "ws_name_warning widget must exist"
    assert overwrite_warn is not None, "ws_overwrite_warning widget must exist"
    assert save_btn is not None, "ws_save button must exist"

    res_expr = reserved_warn["bind"]["visible"]
    ovw_expr = overwrite_warn["bind"]["visible"]
    dis_expr = save_btn["bind"]["disabled"]
    lbl_expr = save_btn["bind"]["label"]

    saved = ["Pale", "Editorial"]

    # Empty and whitespace-only names: no warnings, Save disabled.
    for name in ("", "   ", "\t\n "):
        ctx = {"dialog": {"name": name}, "workspace": {"saved_layouts": saved}}
        assert not _eval_bool(res_expr, ctx), f"{name!r}: reserved warning must be hidden"
        assert not _eval_bool(ovw_expr, ctx), f"{name!r}: overwrite warning must be hidden"
        assert _eval_bool(dis_expr, ctx), f"{name!r}: Save must be disabled"
        assert _eval_str(lbl_expr, ctx) == "Save", f"{name!r}: label must be Save"

    # Reserved name in any case and with surrounding spaces: reserved warning
    # visible, overwrite warning hidden (even if saved_layouts contains it),
    # Save disabled.
    for name in ("Workspace", " Workspace ", "workspace", "  wOrKsPaCe\t", "WORKSPACE"):
        ctx = {"dialog": {"name": name}, "workspace": {"saved_layouts": ["Workspace", *saved]}}
        assert _eval_bool(res_expr, ctx), f"{name!r}: reserved warning must be visible"
        assert not _eval_bool(ovw_expr, ctx), f"{name!r}: overwrite warning must be hidden"
        assert _eval_bool(dis_expr, ctx), f"{name!r}: Save must be disabled"
        assert _eval_str(lbl_expr, ctx) == "Save", f"{name!r}: label must be Save"

    # New name: no warnings, Save enabled with label "Save".
    for name in ("Studio", " Studio "):
        ctx = {"dialog": {"name": name}, "workspace": {"saved_layouts": saved}}
        assert not _eval_bool(res_expr, ctx), f"{name!r}: reserved warning must be hidden"
        assert not _eval_bool(ovw_expr, ctx), f"{name!r}: overwrite warning must be hidden"
        assert not _eval_bool(dis_expr, ctx), f"{name!r}: Save must be enabled"
        assert _eval_str(lbl_expr, ctx) == "Save", f"{name!r}: label must be Save"

    # Existing saved name (verbatim or with surrounding whitespace):
    # overwrite warning visible, Save enabled with label "Overwrite".
    for name in ("Pale", " Pale ", "\tEditorial "):
        ctx = {"dialog": {"name": name}, "workspace": {"saved_layouts": saved}}
        assert not _eval_bool(res_expr, ctx), f"{name!r}: reserved warning must be hidden"
        assert _eval_bool(ovw_expr, ctx), f"{name!r}: overwrite warning must be visible"
        assert not _eval_bool(dis_expr, ctx), f"{name!r}: Save/Overwrite must be enabled"
        assert _eval_str(lbl_expr, ctx) == "Overwrite", f"{name!r}: label must be Overwrite"
