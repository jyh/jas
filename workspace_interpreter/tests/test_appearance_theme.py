"""Item 41: Shared appearance theme colours corpus
(``test_fixtures/appearance_theme/appearance_colors.json``) against the
Python reference loader.

Rust reads the same file in
``jas_dioxus/src/interpreter/workspace.rs::appearance_theme_colors_corpus``
and Swift in
``JasSwift/Tests/Workspace/AppearanceThemeTests.swift::appearanceThemeColorsCorpus``.
"""

from __future__ import annotations

import json
import os

from workspace_interpreter.loader import load_workspace, resolved_theme_colors

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
FIXTURE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "appearance_theme", "appearance_colors.json")


def test_appearance_theme_colors_corpus():
    with open(FIXTURE_PATH, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) >= 4

    ws = load_workspace(os.path.join(REPO_ROOT, "workspace"))
    theme = ws["theme"]

    for c in cases:
        name = c["name"]
        got = resolved_theme_colors(theme, c["appearance"])
        for key, want_val in c["expected_colors"].items():
            assert got.get(key) == want_val, (
                f"{name}: {key}={got.get(key)!r}, expected {want_val!r}"
            )


def test_row700_spec_uses_theme_tokens_not_hardcoded_colors():
    """Row 700: brush_options hint and layout canvas tab pill bind theme tokens,
    not hardcoded dark-only colours or unset CSS variables."""
    ws = load_workspace(os.path.join(REPO_ROOT, "workspace"))

    # 1. brush_options.yaml: bo_body_other hint text uses {{theme.colors.text_dim}}
    def _find_by_id(node, target_id):
        if isinstance(node, dict):
            if node.get("id") == target_id:
                return node
            for v in node.values():
                hit = _find_by_id(v, target_id)
                if hit is not None:
                    return hit
        elif isinstance(node, list):
            for item in node:
                hit = _find_by_id(item, target_id)
                if hit is not None:
                    return hit
        return None

    bo_other = _find_by_id(ws["dialogs"]["brush_options"], "bo_body_other")
    assert bo_other is not None
    hint_color = bo_other["children"][0]["style"]["color"]
    assert hint_color == "{{theme.colors.text_dim}}", f"got {hint_color!r}"

    # 2. layout.yaml: canvas_tab_{{doc.index}} uses tab_active + border theme tokens
    tab = _find_by_id(ws["layout"], "canvas_tab_{{doc.index}}")
    assert tab is not None
    assert tab["style"]["background"] == "{{theme.colors.tab_active}}", (
        f"got {tab['style']['background']!r}"
    )
    assert tab["style"]["border"] == "1px solid {{theme.colors.border}}", (
        f"got {tab['style']['border']!r}"
    )
