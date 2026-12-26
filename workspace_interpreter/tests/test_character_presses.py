"""Presses of the Character panel on a part of a text (the reference's arm).

``test_fixtures/character_apply/panel_presses.json``: the panel's store at its
defaults, one press after another on a range or at a caret, and what the text
holds and what the panel shows at the end. Rust and Swift read the same file
through a typing session."""

from __future__ import annotations

import json
import os

import pytest

from workspace_interpreter.character_law import (
    CHARACTER_EDIT_GROUPS,
    CHARACTER_PANEL_FIELDS,
    PIECE_KEYS,
    element_with_field,
    joined_pieces,
    letter_with_field,
    range_with_field,
    shown_at_caret,
    shown_on_element,
    shown_on_range,
    shown_on_selection,
    shown_values,
    without_the_texts_own,
)

_FILE = os.path.join(os.path.dirname(__file__), "..", "..", "test_fixtures",
                     "character_apply", "panel_presses.json")
with open(_FILE, encoding="utf-8") as _f:
    CASES = json.load(_f)["cases"]

#: The plain text every case begins from.
PLAIN = {"font_family": "Helvetica", "font_size": 30.0}


def _typed(text, pieces, at, letters, waiting):
    """`letters` typed at `at`: they join a piece, then take what waits."""
    out, left = [], at
    for p in pieces:
        if not p.get("content") and p.get("jas_role") == "paragraph":
            out.append(dict(p))
            continue
        n = len(p["content"])
        if 0 <= left <= n:
            new = without_the_texts_own(text, {**p, **waiting, "content": letters})
            out += [{**p, "content": p["content"][:left]}, new,
                    {**p, "content": p["content"][left:]}]
            left = -1
        else:
            out.append(p)
            left = left - n if left > n else -1
    return joined_pieces(out)


def run(case):
    """The pieces at the end, and what the panel shows of them."""
    text, pieces = {**PLAIN, **case["text"]}, case["pieces"]
    panel, waiting, caret = dict(CHARACTER_PANEL_FIELDS), {}, case.get("caret")

    def shown():
        if "range" in case:
            return shown_on_range(text, pieces, *case["range"])
        if caret is None:
            return shown_on_element(text, pieces)
        return shown_at_caret(text, pieces, caret, waiting)

    for field, *value in case["presses"]:
        if field == "type":
            pieces = _typed(text, pieces, caret, value[0], waiting)
            caret += len(value[0])
            continue
        # A button writes the opposite of what the panel shows.
        panel[field] = value[0] if value else not shown()[field]
        if "range" in case:
            pieces = range_with_field(text, pieces, *case["range"], panel, field)
        elif caret is None:
            text, pieces = element_with_field(text, pieces, panel, field)
        else:
            waiting = letter_with_field(
                text, pieces, caret, waiting, panel, field)
    return pieces, shown()


@pytest.mark.parametrize("case", CASES, ids=lambda c: c["name"])
def test_press(case):
    pieces, shown = run(case)
    assert pieces == case.get("expected", case["pieces"])
    want = case.get("shown", {})
    assert {k: shown[k] for k in want} == want


def test_every_field_that_owns_a_setting_is_shown():
    fields = {f for f in CHARACTER_PANEL_FIELDS if CHARACTER_EDIT_GROUPS.get(f)}
    assert set(shown_values(None)) == fields
    whole = [c["shown"] for c in CASES if set(c.get("shown", ())) == fields]
    assert len(whole) >= 5


def test_the_cases_are_not_vacuous():
    assert len(CASES) >= 51
    assert sum("shown" in c for c in CASES) >= 30
    assert {"range", "caret"} <= {k for c in CASES for k in c}
    known = {"content", "jas_role", "text_align", *PIECE_KEYS.values()}
    for c in CASES:
        assert not ("range" in c and "caret" in c), c["name"]
        assert "expected" in c or "shown" in c, c["name"]
        assert all(set(p) <= known for p in c["pieces"] + c.get("expected", []))


def test_a_press_at_a_caret_waits_for_its_own_group_alone():
    waits = letter_with_field(PLAIN, [{"content": "ab"}], 2, {},
                              {**CHARACTER_PANEL_FIELDS, "underline": True},
                              "underline")
    assert waits == {"text_decoration": ["underline"]}


def test_shown_on_selection_across_multiple_texts():
    """Row 912: several texts selected at once show what every letter across
    all selected texts shares, blank or off where they differ."""
    assert shown_on_selection([]) is None
    # Two texts with different sizes and styles, same family.
    t1 = ({**PLAIN}, [{"content": "Hi"}])
    t2 = ({**PLAIN, "font_size": 20.0, "font_weight": "bold"}, [{"content": "Go"}])
    both = shown_on_selection([t1, t2])
    assert both is not None
    assert both["font_family"] == "Helvetica"
    assert both["font_size"] is None
    assert both["style_name"] is None
    assert both["underline"] is False
    # One plain text with a bold word + one all-bold text -> style_name blank, size shared.
    t_mixed = ({**PLAIN}, [{"content": "Hello "}, {"content": "World", "font_weight": "bold"}])
    t_bold = ({**PLAIN, "font_weight": "bold"}, [{"content": "All"}])
    mixed_and_bold = shown_on_selection([t_mixed, t_bold])
    assert mixed_and_bold is not None
    assert mixed_and_bold["style_name"] is None
    assert mixed_and_bold["font_size"] == 30.0
    # Two texts both fully underlined (one via span, one on text) -> underline True.
    u1 = ({**PLAIN}, [{"content": "A", "text_decoration": ["underline"]}])
    u2 = ({**PLAIN, "text_decoration": "underline"}, [])
    under = shown_on_selection([u1, u2])
    assert under is not None
    assert under["underline"] is True
    assert under["strikethrough"] is False


def test_element_with_field_multi_text_paragraph_marker_and_noop():
    """Row 912 write half: object press updates pieces across multiple texts,
    preserves paragraph markers, and is idempotent on a no-op press."""
    # Two selected texts: one with a bold word, one plain italic.
    t1 = ({**PLAIN}, [{"content": "Hello "}, {"content": "World", "font_weight": "bold"}])
    t2 = ({**PLAIN, "font_style": "italic"}, [{"content": "Bye"}])
    panel = {**CHARACTER_PANEL_FIELDS, "style_name": "Regular"}
    t1_now, p1_now = element_with_field(t1[0], t1[1], panel, "style_name")
    t2_now, p2_now = element_with_field(t2[0], t2[1], panel, "style_name")
    assert p1_now == [{"content": "Hello World"}]
    assert p2_now == [{"content": "Bye"}]
    assert t2_now["font_style"] == "normal"
    assert shown_on_selection([(t1_now, p1_now), (t2_now, p2_now)])["style_name"] == "Regular"
    # Second press of the same value changes nothing.
    assert element_with_field(t1_now, p1_now, panel, "style_name") == (t1_now, p1_now)
    # Paragraph marker stays untouched beside updated pieces.
    marker = {"content": "", "jas_role": "paragraph", "text_align": "center"}
    pcs_with_marker = [
        {"content": "Line1", "font_weight": "bold"},
        marker,
        {"content": "Line2"},
    ]
    _, out_pcs = element_with_field(PLAIN, pcs_with_marker, panel, "style_name")
    assert out_pcs == [{"content": "Line1"}, marker, {"content": "Line2"}]


def test_bridge_apply_character_panel_to_selection_object_and_noop_undo():
    """Row 912 / Order 391: the reference bridge routes through
    ``element_with_field``, updates pieces on object-selected Text/TextPath,
    preserves paragraph markers and non-character tspan fields, and pushes
    zero undo steps when nothing changed."""
    from document.document import Document, ElementSelection
    from document.model import Model
    from geometry.element import Layer, Text, TextPath
    from geometry.tspan import Tspan
    from workspace_interpreter.effects import apply_character_panel_to_selection
    from workspace_interpreter.state_store import StateStore

    t = Text(
        x=0, y=0, content="Hello World",
        tspans=(
            Tspan(id=0, content="", jas_role="paragraph", text_align="center"),
            Tspan(id=1, content="Hello "),
            Tspan(id=2, content="World", font_weight="bold"),
        ),
        font_family="Helvetica", font_size=30.0,
    )
    tp = TextPath(
        d=(), content="Hi",
        tspans=(Tspan(id=0, content="Hi", font_weight="bold"),),
        font_family="Helvetica", font_size=30.0,
    )
    doc = Document(
        layers=(Layer(children=(t, tp)),),
        selection=frozenset([
            ElementSelection.all((0, 0)),
            ElementSelection.all((0, 1)),
        ]),
    )
    model = Model()
    model.set_document_unbracketed(doc)

    class _Ctrl:
        pass

    ctrl = _Ctrl()
    ctrl.model = model
    store = StateStore()
    store.init_panel("character_panel_content", {"style_name": "Regular"})

    assert not model.can_undo
    apply_character_panel_to_selection(store, ctrl, "style_name")
    assert model.can_undo
    r_text = model.document.layers[0].children[0]
    r_tp = model.document.layers[0].children[1]
    assert [(p.content, p.jas_role, p.text_align, p.font_weight) for p in r_text.tspans] == [
        ("", "paragraph", "center", None),
        ("Hello World", None, None, None),
    ]
    assert [(p.content, p.font_weight) for p in r_tp.tspans] == [("Hi", None)]
    # Exactly one undo step across both selected elements.
    model.undo()
    assert not model.can_undo
    model.redo()
    # A second identical press is a no-op and pushes zero undo steps.
    model2 = Model()
    model2.set_document_unbracketed(model.document)
    ctrl.model = model2
    assert not model2.can_undo
    apply_character_panel_to_selection(store, ctrl, "style_name")
    assert not model2.can_undo
