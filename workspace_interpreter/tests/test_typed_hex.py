"""A word and the colour it names: typed in a hex box, and read by the expression language.

Held to test_fixtures/algorithms/typed_hex.json, as Rust's and Swift's readers are.
"""
import json
import os

from workspace_interpreter import color_util

FIXTURE = os.path.join(
    os.path.dirname(__file__), "..", "..", "test_fixtures", "algorithms", "typed_hex.json")


def test_every_word_names_its_colour_or_none():
    with open(FIXTURE, encoding="utf-8") as f:
        vectors = json.load(f)["vectors"]
    assert len(vectors) >= 22

    def spell(rgb):
        return None if rgb is None else color_util.rgb_to_hex(*rgb)

    wrong = []
    for v in vectors:
        got = (spell(color_util.typed_hex(v["text"], False)), spell(color_util.typed_hex(v["text"], True)),
               spell(color_util.parse_hex(v["text"])))
        want = (v["typed"], v["web_safe"], v["parsed"])
        if got != want:
            wrong.append((v["name"], got, want))
    assert wrong == []


def test_a_web_safe_channel_is_the_nearest_multiple_of_51():
    for c in range(256):
        n = color_util.web_safe_channel(c)
        assert n % 51 == 0 and abs(n - c) <= 25, c


def test_dialog_hex_boxes_use_typed_hex():
    """Row 692: Color Picker, Swatch Options, and Document Setup hex boxes share typed_hex."""
    from workspace_interpreter import effects, expr, state_store

    ws_path = os.path.join(os.path.dirname(__file__), "..", "..", "workspace", "workspace.json")
    with open(ws_path, encoding="utf-8") as f:
        ws = json.load(f)
    with open(FIXTURE, encoding="utf-8") as f:
        vectors = json.load(f)["vectors"]

    # Expression builtin typed_hex(text, web_safe) agrees with typed_hex.json on every vector.
    for v in vectors:
        got_plain = expr.evaluate("typed_hex(t, false)", {"t": v["text"]}).value
        got_ws = expr.evaluate("typed_hex(t, true)", {"t": v["text"]}).value
        assert got_plain == v["typed"], f"expr typed_hex({v['text']!r}, false)={got_plain!r}, want {v['typed']!r}"
        assert got_ws == v["web_safe"], f"expr typed_hex({v['text']!r}, true)={got_ws!r}, want {v['web_safe']!r}"

    def open_dlg(dlg_id, params=None):
        store = state_store.StateStore()
        effects.run_effects(
            [{"open_dialog": {"id": dlg_id, "params": params or {}}}],
            {},
            store,
            dialogs=ws["dialogs"],
        )
        return store

    # 1. Color Picker: web_only false and true
    for web_only, key in ((False, "typed"), (True, "web_safe")):
        store = open_dlg("color_picker", {"target": "'fill'", "color": "'#0000ff'"})
        store.set_dialog("web_only", web_only)
        cur = "#0000ff"
        for v in vectors:
            store.set_dialog("hex", v["text"])
            if v[key] is not None:
                cur = v[key]
            assert store.get_dialog("color") == cur, f"color_picker web_only={web_only} text={v['text']!r}"
            assert store.get_dialog("hex") == cur[1:], f"color_picker hex web_only={web_only} text={v['text']!r}"

    # 2. Swatch Options: rgb and web_safe_rgb (so_hex uses typed_hex without web-safe snapping,
    # matching dialog_actions/panel_menu_actions.json::swatch_options_ok_edits_the_selected_swatch)
    for mode in ("rgb", "web_safe_rgb"):
        store = open_dlg(
            "swatch_options",
            {"mode": "'edit'", "color": "'#0000ff'", "color_mode": f"'{mode}'", "swatch_name": "'Blue'"},
        )
        cur = "#0000ff"
        for v in vectors:
            store.set_dialog("hex", v["text"])
            if v["typed"] is not None:
                cur = v["typed"]
            assert store.get_dialog("color") == cur, f"swatch_options mode={mode} text={v['text']!r}"
            assert store.get_dialog("hex") == cur[1:], f"swatch_options hex mode={mode} text={v['text']!r}"

    # 3. Document Setup: grid_color and paper_color
    store = open_dlg("document_setup")
    for field, start in (("grid_color", "#cccccc"), ("paper_color", "#ffffff")):
        assert store.get_dialog(field) == start
        cur = start
        for v in vectors:
            store.set_dialog(field, v["text"])
            if v["typed"] is not None:
                cur = v["typed"]
            assert store.get_dialog(field) == cur, f"document_setup {field} text={v['text']!r}"
