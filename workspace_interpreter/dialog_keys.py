"""What a key does while a dialog is open (SCHEMA.md, "Keys While a Dialog Is
Open").

Pure: the dialog's compiled spec, the chord and an evaluation context in, the
answer out. ``{"act": "dismiss"}`` closes the topmost dialog, ``{"act":
"press", "widget": <id>}`` presses its default button, and ``None`` means that
the app does nothing with the key. In all three the key reaches nothing behind
the dialog. The host enters the word being typed BEFORE it asks about Enter.
Pinned across languages by
``test_fixtures/dialog_keys/dialog_key_answers.json``.
"""

from workspace_interpreter.expr import evaluate


def primary_buttons(node) -> list:
    """Every ``variant: primary`` button under ``node``, at any depth."""
    if isinstance(node, list):
        return [b for v in node for b in primary_buttons(v)]
    if not isinstance(node, dict):
        return []
    own = [node] if node.get("type") == "button" and node.get("variant") == "primary" else []
    return own + [b for v in node.values() for b in primary_buttons(v)]


def dialog_key(dialog: dict, chord: dict, ctx: dict):
    """The answer to ``chord`` (``{key, ctrl, shift, alt, meta}``) with
    ``dialog`` open. ``chord["repeat"]`` is a key repeated because it is held;
    ``chord["the_controls"]`` says that the focused control has a use of its own
    for Enter."""
    if any(chord.get(k) for k in ("ctrl", "shift", "alt", "meta", "repeat")):
        return None
    if chord.get("key") == "Escape":
        return {"act": "dismiss"}
    if chord.get("key") != "Enter" or chord.get("the_controls") or dialog.get("modal") is False:
        return None
    for button in primary_buttons(dialog.get("content")):
        disabled = (button.get("bind") or {}).get("disabled")
        if not button.get("id") or (disabled and evaluate(disabled, ctx).to_bool()):
            return None
        return {"act": "press", "widget": button["id"]}
    return None
