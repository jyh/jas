"""Census of every `per_document` declaration in the compiled workspace bundle.

SCHEMA.md (Per-Document State, and its Lifecycle Summary) keys a state field
declared `per_document: true` by the active document so a document switch shows
that document's value, while keeping undeclared fields across a switch.

This test pins the exact set of `per_document` keys in `workspace/workspace.json`
at any depth and flags any non-True value with a leading `!` so a mistyped flag
(such as the string `"true"`) fails the census too.
"""

from __future__ import annotations

import json
import pathlib

ROOT = pathlib.Path(__file__).resolve().parents[2]
WORKSPACE_JSON = ROOT / "workspace" / "workspace.json"

EXPECTED_PER_DOCUMENT_KEYS: frozenset[str] = frozenset({
    # Previously declared per-document keys (3):
    "panels/layers_panel_content/state/next_layer_color_index",
    "panels/opacity_panel_content/state/new_masks_clipping",
    "panels/opacity_panel_content/state/new_masks_inverted",
    # Layers panel keys naming objects of one document (5):
    "panels/layers_panel_content/state/layers_panel_selection",
    "panels/layers_panel_content/state/collapsed_paths",
    "panels/layers_panel_content/state/renaming_element",
    "panels/layers_panel_content/state/solo_path",
    "panels/layers_panel_content/state/solo_saved",
    # Artboards panel keys naming objects of one document (3):
    "panels/artboards_panel_content/state/artboards_panel_selection",
    "panels/artboards_panel_content/state/panel_selection_anchor",
    "panels/artboards_panel_content/state/renaming_artboard",
    "panels/artboards_panel_content/state/renaming_on_canvas",
})


def _collect_per_document_paths(node: object, prefix: str = "") -> set[str]:
    """Walk a decoded JSON tree at any depth and collect every mapping holding
    a `per_document` key as its `/`-joined path, prefixed `!` if the value is
    not boolean `True`."""
    found: set[str] = set()
    if isinstance(node, dict):
        if "per_document" in node:
            entry = prefix if node["per_document"] is True else f"!{prefix}"
            found.add(entry)
        for key, value in node.items():
            child = f"{prefix}/{key}" if prefix else str(key)
            found.update(_collect_per_document_paths(value, child))
    elif isinstance(node, list):
        for idx, value in enumerate(node):
            child = f"{prefix}/{idx}" if prefix else str(idx)
            found.update(_collect_per_document_paths(value, child))
    return found


def test_census_collects_nested_per_document_flags_and_marks_non_true():
    planted = {
        "a": [
            {"b": {"per_document": True}},
            {"c": {"per_document": "yes"}},
        ]
    }
    assert _collect_per_document_paths(planted) == {"a/0/b", "!a/1/c"}


def test_workspace_per_document_keys_match_census():
    bundle = json.loads(WORKSPACE_JSON.read_text(encoding="utf-8"))
    found = _collect_per_document_paths(bundle)
    missing = sorted(EXPECTED_PER_DOCUMENT_KEYS - found)
    unexpected = sorted(found - EXPECTED_PER_DOCUMENT_KEYS)
    assert not missing and not unexpected, (
        "per_document census mismatch:\n"
        f"  missing ({len(missing)}): {missing}\n"
        f"  unexpected ({len(unexpected)}): {unexpected}"
    )
