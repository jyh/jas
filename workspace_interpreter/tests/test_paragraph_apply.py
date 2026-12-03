"""Paragraph-panel apply law (reference arm).

Runs the shared cross-language corpus
``test_fixtures/paragraph_apply/text_anchor.json`` against
``workspace_interpreter.paragraph_law`` and the ``workspace_interpreter.effects``
bridge — the same fixture Rust (``cross_language_test.rs``,
``paragraph_apply_text_anchor_corpus``) and Swift
(``ParagraphAnchorCorpusTests``) run — plus the wrapper-repair, identity-omission,
unanimity, live-predicate, and ``toggle_paragraph_field`` /
``reset_paragraph_panel`` effect-runner invariants.
"""

from __future__ import annotations

import dataclasses
import json
import os
import sys

_JAS_DIR = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", "jas"))
if _JAS_DIR not in sys.path:
    sys.path.insert(0, _JAS_DIR)

FIXTURE = os.path.join(
    os.path.dirname(__file__), "..", "..", "test_fixtures", "paragraph_apply",
    "text_anchor.json",
)

WORKSPACE_JSON = os.path.join(
    os.path.dirname(__file__), "..", "..", "workspace", "workspace.json",
)


def _load_corpus() -> dict:
    with open(FIXTURE, encoding="utf-8") as f:
        return json.load(f)


class _FakeModel:
    def __init__(self, document):
        self.document = document
        self.edits = 0

    def edit_document(self, doc):
        self.document = doc
        self.edits += 1


class _FakeController:
    def __init__(self, model):
        self.model = model


def _anchors_of_layer0(doc) -> list[str | None]:
    from geometry.element import Text
    return [
        child.text_anchor if isinstance(child, Text) else None
        for child in doc.layers[0].children
    ]


def _text_doc(area: bool = False):
    from document.document import Document, ElementSelection
    from geometry.element import Layer, Text
    elem = Text(
        x=0.0, y=16.0, content="hello",
        width=100.0 if area else 0.0,
        height=40.0 if area else 0.0,
    )
    return Document(
        layers=(Layer(children=(elem,)),),
        selection=frozenset({ElementSelection.all((0, 0))}),
    )


def _wrapper_of(doc):
    from geometry.element import Text
    elem = doc.get_element((0, 0))
    assert isinstance(elem, Text)
    for ts in elem.tspans:
        if ts.jas_role == "paragraph":
            return ts
    raise AssertionError("no paragraph wrapper on element")


# ── Shared cross-language corpus: test_fixtures/paragraph_apply/text_anchor.json ──


def test_paragraph_apply_text_anchor_corpus():
    from document.document import ElementSelection
    from geometry.element import Text, TextPath
    from geometry.svg import svg_to_document
    from workspace_interpreter.effects import apply_paragraph_panel_to_selection
    from workspace_interpreter.paragraph_law import PARAGRAPH_PANEL
    from workspace_interpreter.state_store import StateStore

    corpus = _load_corpus()
    setup = svg_to_document(corpus["setup_svg"])
    # Setup precondition: refused by name rather than let pass on wrong kinds.
    kinds = [
        ("area" if e.is_area_text else "point") if isinstance(e, Text)
        else "path" if isinstance(e, TextPath)
        else "other"
        for e in setup.layers[0].children
    ]
    assert kinds == ["point", "point", "area", "path", "point"], (
        f"paragraph_apply setup does not load as the corpus describes: {kinds}"
    )

    ran = 0
    for vec in corpus["vectors"]:
        name = vec["name"]
        sel = frozenset(ElementSelection.all((0, i)) for i in vec["select"])
        doc = dataclasses.replace(setup, selection=sel)
        model = _FakeModel(doc)
        store = StateStore()
        store.init_panel(PARAGRAPH_PANEL, {})
        for k, v in vec["panel"].items():
            store.set_panel(PARAGRAPH_PANEL, k, v)
        apply_paragraph_panel_to_selection(store, _FakeController(model))
        got = _anchors_of_layer0(model.document)
        assert got == vec["expected"], f"paragraph_apply text_anchor '{name}': {got!r} != {vec['expected']!r}"
        ran += 1
    assert ran >= 5, f"paragraph_apply corpus ran only {ran} vectors"


# ── Workspace schema partition & defaults ────────────────────────────────────


def test_yaml_keys_partition_into_sixteen_fields_and_two_predicates():
    from workspace_interpreter.paragraph_law import (
        PARAGRAPH_PANEL,
        PARAGRAPH_PANEL_FIELDS,
        is_field_key,
    )
    with open(WORKSPACE_JSON, encoding="utf-8") as f:
        state = json.load(f)["panels"][PARAGRAPH_PANEL]["state"]
    declared = {
        k: (v.get("default") if isinstance(v, dict) else v)
        for k, v in state.items()
    }
    owns = [k for k in declared if is_field_key(k)]
    derived = sorted(k for k in declared if not is_field_key(k))
    assert len(owns) == 16, f"expected 16 document-writing keys, got {owns}"
    assert derived == ["area_text_selected", "text_selected"], derived
    for field, default in PARAGRAPH_PANEL_FIELDS.items():
        assert field in declared, f"{field} missing from workspace"
        assert default == declared[field], (
            f"{field}: {default!r} != workspace default {declared[field]!r}"
        )
    for k in ("text_selected", "area_text_selected", "not_a_field", ""):
        assert not is_field_key(k), k
    assert is_field_key("align_left")
    assert is_field_key("hanging_punctuation")


# ── Alignment radio & mutual exclusions ──────────────────────────────────────


def test_seven_alignment_states_pairwise_distinct_and_round_trip():
    from workspace_interpreter.paragraph_law import (
        ALIGN_KEYS,
        ParagraphPanelState,
        apply_align_radio,
        paragraph_align_attrs,
    )
    pairs = []
    for key in ALIGN_KEYS:
        pp = ParagraphPanelState()
        pp.set_field(key, True)
        flags = [getattr(pp, k) for k in ALIGN_KEYS]
        assert sum(flags) == 1, f"{key} left {flags}"
        pair = paragraph_align_attrs(pp)
        pairs.append(pair)
        back = ParagraphPanelState()
        apply_align_radio(back, pair[0] or "", pair[1] or "")
        assert [getattr(back, k) for k in ALIGN_KEYS] == flags, (
            f"{key} did not survive round trip through {pair!r}"
        )
    assert len(set(pairs)) == 7, f"duplicate alignment pairs: {pairs}"
    assert pairs[0] == (None, None), "align_left must omit both attributes"


def test_list_mutual_exclusion_and_type_guards():
    from workspace_interpreter.paragraph_law import ParagraphPanelState
    pp = ParagraphPanelState()
    pp.set_field("bullets", "bullet-disc")
    assert pp.bullets == "bullet-disc"
    pp.set_field("numbered_list", "num-decimal")
    assert pp.numbered_list == "num-decimal"
    assert pp.bullets == ""
    # Empty string means "no marker", must NOT clear the other list field.
    pp.set_field("bullets", "")
    assert pp.numbered_list == "num-decimal"
    pp.set_field("bullets", "bullet-square")
    assert pp.numbered_list == ""
    # Wrong JSON types leave the field alone (including bool vs int in Python).
    pp.set_field("left_indent", "not a number")
    pp.set_field("left_indent", True)
    assert pp.left_indent == 0.0
    pp.set_field("hyphenate", 12)
    assert pp.hyphenate is False
    pp.set_field("bullets", True)
    assert pp.bullets == "bullet-square"


# ── Wrapper repair & fresh IDs ───────────────────────────────────────────────


def test_ensure_paragraph_wrapper_prepend_repair_and_reuse():
    from geometry.tspan import Tspan
    from workspace_interpreter.paragraph_law import ensure_paragraph_wrapper

    # Prepend with fresh ID (max + 1) when none exists.
    tspans = [Tspan(id=0, content="hello"), Tspan(id=7, content="world")]
    idx = ensure_paragraph_wrapper(tspans)
    assert idx == [0]
    assert len(tspans) == 3
    assert tspans[0].jas_role == "paragraph"
    assert tspans[0].content == ""
    assert tspans[0].id == 8
    assert [t.content for t in tspans[1:]] == ["hello", "world"]

    # Reuse existing empty wrapper without inserting a second.
    idx2 = ensure_paragraph_wrapper(tspans)
    assert idx2 == [0]
    assert len(tspans) == 3

    # Repair corrupt wrapper carrying content: demote keeping content/id/char
    # overrides, prepend fresh empty wrapper inheriting paragraph attrs.
    bad = Tspan(
        id=3, content="trapped", font_weight="bold",
        jas_role="paragraph", text_align="center", jas_left_indent=12.0,
    )
    tail = Tspan(id=5, content="tail")
    repaired = [bad, tail]
    ridx = ensure_paragraph_wrapper(repaired)
    assert ridx == [0]
    assert [t.id for t in repaired] == [6, 3, 5]
    assert repaired[0].jas_role == "paragraph"
    assert repaired[0].content == ""
    assert repaired[0].text_align == "center"
    assert repaired[0].jas_left_indent == 12.0
    assert repaired[1].content == "trapped"
    assert repaired[1].font_weight == "bold"
    assert repaired[1].jas_role is None
    assert repaired[1].text_align is None
    assert repaired[1].jas_left_indent is None


# ── Identity omission, negative indent, scoping clobber guard, unanimity ─────


def test_default_panel_omits_every_attribute_and_preserves_dialog_detail():
    from geometry.tspan import Tspan
    from workspace_interpreter.paragraph_law import (
        ParagraphPanelState,
        apply_to_document,
    )
    doc = _text_doc(area=True)
    seeded_wrapper = Tspan(
        id=1, jas_role="paragraph",
        jas_word_spacing_min=0.8, jas_word_spacing_desired=1.0,
        jas_word_spacing_max=1.33, jas_glyph_scaling_min=0.97,
        jas_hyphenate_limit=2.0, jas_hyphenate_zone=36.0,
        jas_single_word_justify="full_justify",
    )
    elem = doc.get_element((0, 0))
    doc = doc.replace_element(
        (0, 0), dataclasses.replace(elem, tspans=(seeded_wrapper, Tspan(id=0, content="hello"))),
    )

    pp = ParagraphPanelState()
    pp.set_field("align_right", True)
    pp.set_field("left_indent", 12.0)
    pp.set_field("first_line_indent", -8.0)
    pp.set_field("space_before", 4.0)
    pp.set_field("hyphenate", True)
    pp.set_field("bullets", "bullet-disc")
    doc, changed = apply_to_document(doc, pp)
    assert changed
    w = _wrapper_of(doc)
    assert w.text_align == "right"
    assert w.jas_left_indent == 12.0
    assert w.text_indent == -8.0
    assert w.jas_space_before == 4.0
    assert w.jas_hyphenate is True
    assert w.jas_list_style == "bullet-disc"
    # Dialog-owned attributes must survive panel apply.
    assert w.jas_word_spacing_min == 0.8
    assert w.jas_word_spacing_desired == 1.0
    assert w.jas_word_spacing_max == 1.33
    assert w.jas_glyph_scaling_min == 0.97
    assert w.jas_hyphenate_limit == 2.0
    assert w.jas_hyphenate_zone == 36.0
    assert w.jas_single_word_justify == "full_justify"

    # Default panel clears all 10 panel-owned attributes via identity omission,
    # still leaving dialog-owned attributes intact.
    doc, changed = apply_to_document(doc, ParagraphPanelState())
    assert changed
    w2 = _wrapper_of(doc)
    for attr in (
        "text_align", "text_align_last", "text_indent",
        "jas_left_indent", "jas_right_indent",
        "jas_space_before", "jas_space_after",
        "jas_hyphenate", "jas_hanging_punctuation", "jas_list_style",
    ):
        assert getattr(w2, attr) is None, f"{attr} was not omitted: {getattr(w2, attr)!r}"
    assert w2.jas_word_spacing_min == 0.8
    assert w2.jas_single_word_justify == "full_justify"


def test_sync_from_wrappers_requires_unanimity():
    from geometry.tspan import Tspan
    from workspace_interpreter.paragraph_law import (
        ParagraphPanelState,
        sync_from_wrappers,
    )
    a = Tspan(jas_role="paragraph", jas_left_indent=10.0, text_align="center")
    b = Tspan(jas_role="paragraph", jas_left_indent=99.0, text_align="center")
    pp = ParagraphPanelState(left_indent=7.0)
    sync_from_wrappers(pp, [a, b])
    assert pp.left_indent == 7.0
    assert pp.align_center is True

    c = Tspan(jas_role="paragraph", jas_left_indent=10.0, text_align="center")
    pp2 = ParagraphPanelState(left_indent=7.0)
    sync_from_wrappers(pp2, [a, c])
    assert pp2.left_indent == 10.0


def test_live_values_and_apply_field_guard():
    from document.document import Document
    from workspace_interpreter.effects import apply_paragraph_field
    from workspace_interpreter.paragraph_law import (
        PARAGRAPH_PANEL,
        PARAGRAPH_PANEL_FIELDS,
        live_values,
    )
    from workspace_interpreter.state_store import StateStore

    empty = Document()
    lv_empty = live_values(empty)
    assert lv_empty["text_selected"] is False
    assert lv_empty["area_text_selected"] is False

    point = _text_doc(area=False)
    lv_point = live_values(point)
    assert lv_point["text_selected"] is True
    assert lv_point["area_text_selected"] is False
    assert set(lv_point) == set(PARAGRAPH_PANEL_FIELDS) | {"text_selected", "area_text_selected"}

    area = _text_doc(area=True)
    lv_area = live_values(area)
    assert lv_area["text_selected"] is True
    assert lv_area["area_text_selected"] is True

    model = _FakeModel(point)
    store = StateStore()
    store.init_panel(PARAGRAPH_PANEL, {})
    assert not apply_paragraph_field(store, _FakeController(model), "text_selected")
    assert not apply_paragraph_field(store, _FakeController(model), "area_text_selected")
    assert not apply_paragraph_field(store, _FakeController(model), "not_a_field")
    assert model.edits == 0
    store.set_panel(PARAGRAPH_PANEL, "align_center", True)
    assert apply_paragraph_field(store, _FakeController(model), "align_center")
    assert model.edits == 1
    assert model.document.get_element((0, 0)).text_anchor == "middle"


# ── Shipped effect verbs: toggle_paragraph_field & reset_paragraph_panel ─────


def test_toggle_paragraph_field_and_reset_paragraph_panel_effects():
    from geometry.test_json import document_to_test_json
    from workspace_interpreter.effects import run_effects
    from workspace_interpreter.paragraph_law import PARAGRAPH_PANEL
    from workspace_interpreter.state_store import StateStore

    doc = _text_doc(area=False)
    store = StateStore(document=json.loads(document_to_test_json(doc)))
    store.init_panel(PARAGRAPH_PANEL, {"hanging_punctuation": False, "hyphenate": False})

    # Toggle hanging_punctuation ON (preserves no unknown_effect).
    diags: list = []
    run_effects([{"toggle_paragraph_field": "hanging_punctuation"}], {}, store, diagnostics=diags)
    assert [d for d in diags if d.get("reason") == "unknown_effect"] == []
    assert store.get_panel(PARAGRAPH_PANEL, "hanging_punctuation") is True
    tspans = store._document["layers"][0]["children"][0]["tspans"]
    wrapper = next(t for t in tspans if t["jas_role"] == "paragraph")
    assert wrapper["jas_hanging_punctuation"] is True

    # Toggle hyphenate ON — must preserve hanging_punctuation from document!
    diags = []
    run_effects([{"toggle_paragraph_field": "hyphenate"}], {}, store, diagnostics=diags)
    assert [d for d in diags if d.get("reason") == "unknown_effect"] == []
    tspans = store._document["layers"][0]["children"][0]["tspans"]
    wrapper = next(t for t in tspans if t["jas_role"] == "paragraph")
    assert wrapper["jas_hanging_punctuation"] is True
    assert wrapper["jas_hyphenate"] is True

    # Unknown toggle field is named unknown_effect under Rust/Swift's key.
    diags = []
    run_effects([{"toggle_paragraph_field": "no_such_field"}], {}, store, diagnostics=diags)
    assert [(d["key"], d["reason"]) for d in diags] == [
        ("toggle_paragraph_field:no_such_field", "unknown_effect"),
    ]

    # Reset paragraph panel clears wrapper attrs and panel state.
    diags = []
    run_effects([{"reset_paragraph_panel": True}], {}, store, diagnostics=diags)
    assert [d for d in diags if d.get("reason") == "unknown_effect"] == []
    assert store.get_panel(PARAGRAPH_PANEL, "hanging_punctuation") is False
    assert store.get_panel(PARAGRAPH_PANEL, "hyphenate") is False
    assert store.get_panel(PARAGRAPH_PANEL, "align_left") is True
    tspans = store._document["layers"][0]["children"][0]["tspans"]
    wrapper = next(t for t in tspans if t["jas_role"] == "paragraph")
    assert wrapper["jas_hanging_punctuation"] is None
    assert wrapper["jas_hyphenate"] is None
