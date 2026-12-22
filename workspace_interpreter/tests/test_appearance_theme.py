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
