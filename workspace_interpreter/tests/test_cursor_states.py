"""Row 528: shared table of tool state -> cursor and shell mappings.

Pins test_fixtures/cursor_states/cursor_states.json against:
- every workspace/tools/*.yaml tool's static `cursor:` declaration,
- every mode enum value of dynamic tools (hand, zoom, artboard),
- valid WinUI 3 InputSystemCursorShape names on the Windows column,
- presence of the Windows FFI export binding (`jas_canvas_cursor`) and
  `CursorWire` mapping table in `prototypes/sb_winui/`.
"""

from __future__ import annotations

import json
import os
import re

import yaml

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
FIXTURE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "cursor_states", "cursor_states.json")
TOOLS_DIR = os.path.join(REPO_ROOT, "workspace", "tools")
SB_WINUI_DIR = os.path.join(REPO_ROOT, "prototypes", "sb_winui")

# Complete Microsoft.UI.Input.InputSystemCursorShape enum in Windows App SDK 1.8.
VALID_WINUI_SHAPES = frozenset({
    "Arrow",
    "Cross",
    "Hand",
    "Help",
    "IBeam",
    "Person",
    "Pin",
    "SizeAll",
    "SizeNortheastSouthwest",
    "SizeNorthSouth",
    "SizeNorthwestSoutheast",
    "SizeWestEast",
    "UniversalNo",
    "UpArrow",
    "Wait",
})


def _drawn_cursors():
    """The names CursorArt.cs draws; an unknown one would show the stock arrow."""
    with open(os.path.join(SB_WINUI_DIR, "CursorArt.cs"), encoding="utf-8") as f:
        return set(re.findall(r'"([a-z_]+)"', f.read()))


def _load_fixture() -> dict:
    with open(FIXTURE_PATH, encoding="utf-8") as f:
        return json.load(f)


def test_cursor_states_fixture_covers_all_workspace_tool_cursors():
    fixture = _load_fixture()
    tool_states = fixture["tool_states"]
    shell_mappings = fixture["shell_mappings"]

    assert len(tool_states) >= 35
    assert len(shell_mappings) >= 20

    # Every tool YAML cursor value must appear in shell_mappings.
    yaml_files = sorted(f for f in os.listdir(TOOLS_DIR) if f.endswith(".yaml"))
    assert len(yaml_files) >= 25
    for fname in yaml_files:
        with open(os.path.join(TOOLS_DIR, fname), encoding="utf-8") as f:
            spec = yaml.safe_load(f)
        cursor = spec.get("cursor")
        assert cursor in shell_mappings, f"{fname}: cursor {cursor!r} missing from shell_mappings"

    # Every expected cursor in tool_states must appear in shell_mappings.
    for row in tool_states:
        exp = row["expected"]
        assert exp in shell_mappings, f"{row['id']}: expected {exp!r} missing from shell_mappings"

    # Every dynamic tool's declared mode enum values must be covered.
    for dyn_id in ("hand", "zoom", "artboard"):
        with open(os.path.join(TOOLS_DIR, f"{dyn_id}.yaml"), encoding="utf-8") as f:
            spec = yaml.safe_load(f)
        declared_modes = set(spec["state"]["mode"]["enum"])
        covered_modes = {
            row["state"].get("mode")
            for row in tool_states
            if row["tool"] == dyn_id and "mode" in row["state"]
        }
        assert declared_modes <= covered_modes, (
            f"{dyn_id}: missing mode coverage: {sorted(declared_modes - covered_modes)}"
        )

    # Every shell mapping must have valid web, macos, and windows entries.
    for token, mapping in shell_mappings.items():
        assert isinstance(mapping["web"], str) and mapping["web"], f"{token}: empty web mapping"
        assert isinstance(mapping["macos"], str) and mapping["macos"], f"{token}: empty macos mapping"
        win = mapping["windows"]
        drawn = win.startswith("art:") and win[len("art:"):] in _drawn_cursors()
        assert win in VALID_WINUI_SHAPES or drawn, (
            f"{token}: {win!r} is neither a WinUI InputSystemCursorShape nor a drawing of CursorArt.cs"
        )


def test_windows_shell_wires_jas_canvas_cursor_and_cursor_table():
    fixture = _load_fixture()
    shell_mappings = fixture["shell_mappings"]

    with open(os.path.join(SB_WINUI_DIR, "JasCore.cs"), encoding="utf-8") as f:
        jas_core = f.read()
    assert "jas_canvas_cursor" in jas_core, "JasCore.cs does not bind jas_canvas_cursor"

    with open(os.path.join(SB_WINUI_DIR, "Canvas.cs"), encoding="utf-8") as f:
        canvas_cs = f.read()
    assert "jas_canvas_cursor" in canvas_cs or "ReadCanvasCursor" in canvas_cs, (
        "Canvas.cs does not read jas_canvas_cursor"
    )

    cursor_wire_path = os.path.join(SB_WINUI_DIR, "CursorWire.cs")
    assert os.path.isfile(cursor_wire_path), "prototypes/sb_winui/CursorWire.cs missing"
    with open(cursor_wire_path, encoding="utf-8") as f:
        wire_src = f.read()

    # Every canonical cursor token in shell_mappings must be mapped in CursorWire.cs.
    parsed = {
        k: (None if raw == "null" else val)
        for k, raw, val in re.findall(r'\["([^"]+)"\]\s*=\s*(null|"([^"]+)")', wire_src)
    }
    expected = {k: v["windows"] for k, v in shell_mappings.items()}
    assert parsed == expected, f"CursorWire.cs table differs from cursor_states.json"
