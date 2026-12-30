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
SINGLE_FIELD_FIXTURE = os.path.join(
    os.path.dirname(__file__), "..", "..", "test_fixtures", "paragraph_apply",
    "single_field_write.json",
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


def test_paragraph_apply_single_field_write_corpus():
    from document.document import ElementSelection
    from document.model import Model
    from geometry.element import Text, TextPath
    from geometry.svg import svg_to_document
    from workspace_interpreter.effects import apply_paragraph_field
    from workspace_interpreter.paragraph_law import (
        PARAGRAPH_PANEL,
        ParagraphPanelState,
        apply_to_document,
        live_values,
    )
    from workspace_interpreter.state_store import StateStore

    wrapper_attrs = (
        "text_align", "text_align_last", "text_indent",
        "jas_left_indent", "jas_right_indent",
        "jas_space_before", "jas_space_after",
        "jas_hyphenate", "jas_hanging_punctuation", "jas_list_style",
    )

    def _wrapper_dict(elem):
        ws = [t for t in elem.tspans if t.jas_role == "paragraph"]
        assert ws, f"expected paragraph wrapper on {elem!r}"
        w = ws[0]
        return {a: getattr(w, a) for a in wrapper_attrs if getattr(w, a) is not None}

    with open(SINGLE_FIELD_FIXTURE, encoding="utf-8") as f:
        corpus = json.load(f)

    ran = 0
    for vec in corpus["vectors"]:
        name = vec["name"]
        doc = svg_to_document(vec["svg"])
        sel = frozenset(ElementSelection.all((0, i)) for i in vec["select"])
        doc = dataclasses.replace(doc, selection=sel)
        model = Model()
        model.set_document_unbracketed(doc)
        store = StateStore()
        store.init_panel(PARAGRAPH_PANEL, {})
        for k, v in vec.get("seed_panel", {}).items():
            store.set_panel(PARAGRAPH_PANEL, k, v)
        if "expect_live_before" in vec:
            lv = live_values(model.document)
            for k, want in vec["expect_live_before"].items():
                assert lv.get(k) == want, f"{name} live_before[{k}]: {lv.get(k)!r} != {want!r}"
        for step in vec["writes"]:
            if step.get("reset"):
                new_doc, changed = apply_to_document(model.document, ParagraphPanelState())
                if changed:
                    model.edit_document(new_doc)
            else:
                field = step["field"]
                store.set_panel(PARAGRAPH_PANEL, field, step["value"])
                apply_paragraph_field(store, _FakeController(model), field)
        if "expect_live_after" in vec:
            lv = live_values(model.document)
            for k, want in vec["expect_live_after"].items():
                assert lv.get(k) == want, f"{name} live_after[{k}]: {lv.get(k)!r} != {want!r}"
        for idx, exp in enumerate(vec["expect_elements"]):
            el = model.document.layers[0].children[idx]
            assert isinstance(el, (Text, TextPath)), f"{name}[{idx}]: expected Text/TextPath"
            if "text_anchor" in exp:
                assert isinstance(el, Text)
                assert el.text_anchor == exp["text_anchor"], (
                    f"{name}[{idx}] text_anchor: {el.text_anchor!r} != {exp['text_anchor']!r}"
                )
            got_w = _wrapper_dict(el)
            assert got_w == exp["wrapper"], f"{name}[{idx}] wrapper: {got_w!r} != {exp['wrapper']!r}"
        if "expect_undo_steps" in vec:
            undo_steps = 0
            while model.can_undo:
                model.undo()
                undo_steps += 1
            assert undo_steps == vec["expect_undo_steps"], (
                f"{name} undo_steps: {undo_steps} != {vec['expect_undo_steps']}"
            )
        ran += 1
    assert ran >= 26, f"single_field_write corpus ran only {ran} vectors"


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


def test_the_paragraph_dialogs_preview_shows_what_they_would_write_and_cancel_puts_it_back():
    """Preview, while it is ticked, writes the open dialog's fields to the
    selected wrappers with no undo step; a field at its default is left out;
    unticked, and after Cancel, the document is the one it opened on."""
    from geometry.test_json import document_to_test_json
    from workspace_interpreter.effects import run_effects
    from workspace_interpreter.loader import load_workspace
    from workspace_interpreter.state_store import StateStore
    ws = load_workspace(os.path.dirname(WORKSPACE_JSON))
    for dialog, key, attr, value in (("paragraph_hyphenation", "hyphenate_min_word", "jas_hyphenate_min_word", 9),
                                     ("paragraph_justification", "word_spacing_min", "jas_word_spacing_min", 70)):
        store = StateStore(document=json.loads(document_to_test_json(_text_doc(area=True))))
        before = store._held_model().document.layers
        def run(effects):
            run_effects(effects, {}, store, actions=ws["actions"], dialogs=ws["dialogs"], diagnostics=[])
        run([{"open_dialog": {"id": dialog}}])
        run([{"set": {f"dialog.{key}": value}}])
        assert store._held_model().document.layers == before, "Preview is not ticked"
        run([{"set": {"dialog.preview": "true"}}])
        w = _wrapper_of(store._held_model().document)
        assert getattr(w, attr) == value
        assert w.jas_hyphenate_min_before is None and w.jas_letter_spacing_min is None, "a default is left out"
        assert not store._held_model().can_undo
        run([{"set": {"dialog.preview": "false"}}])
        assert store._held_model().document.layers == before
        run([{"set": {"dialog.preview": "true"}}, {"close_dialog": None}])
        assert store._held_model().document.layers == before
        assert not store._held_model().can_undo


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


# ── Review findings (LOW 3, LOW 1, LOW 2) and mutation-gap tests ─────────────


def test_apply_paragraph_field_uses_selection_not_stale_store():
    """LOW 3 / kills mutant E07: apply_paragraph_field bases untouched fields
    on the selection, not on stale values in the store.
    """
    from geometry.tspan import Tspan
    from workspace_interpreter.effects import apply_paragraph_field
    from workspace_interpreter.paragraph_law import PARAGRAPH_PANEL
    from workspace_interpreter.state_store import StateStore

    doc = _text_doc(area=False)
    elem = doc.get_element((0, 0))
    doc = doc.replace_element(
        (0, 0),
        dataclasses.replace(
            elem,
            tspans=(
                Tspan(id=1, jas_role="paragraph", jas_left_indent=12.0),
                Tspan(id=0, content="hello"),
            ),
        ),
    )
    model = _FakeModel(doc)
    store = StateStore()
    # Stale store still has left_indent == 0.0 while the document has 12.0.
    store.init_panel(PARAGRAPH_PANEL, {"left_indent": 0.0, "align_center": True})

    assert apply_paragraph_field(store, _FakeController(model), "align_center") is True
    assert model.edits == 1
    w = _wrapper_of(model.document)
    assert w.jas_left_indent == 12.0, f"stale store clobbered jas_left_indent: {w.jas_left_indent!r}"
    assert w.text_align == "center"
    assert model.document.get_element((0, 0)).text_anchor == "middle"


def test_no_document_paragraph_effects_are_noops():
    """LOW 1: with no document, toggle_paragraph_field emits no diagnostic and
    neither toggle_paragraph_field nor reset_paragraph_panel modifies the store.
    """
    from workspace_interpreter.effects import run_effects
    from workspace_interpreter.paragraph_law import PARAGRAPH_PANEL
    from workspace_interpreter.state_store import StateStore

    store = StateStore()
    assert store._document is None
    store.init_panel(
        PARAGRAPH_PANEL,
        {"left_indent": 33.0, "hyphenate": True, "hanging_punctuation": True},
    )

    diags: list = []
    run_effects([{"toggle_paragraph_field": "no_such_field"}], {}, store, diagnostics=diags)
    assert diags == [], f"no-document unknown toggle emitted diagnostics: {diags!r}"

    diags = []
    run_effects([{"toggle_paragraph_field": "hyphenate"}], {}, store, diagnostics=diags)
    assert diags == []
    assert store.get_panel(PARAGRAPH_PANEL, "hyphenate") is True

    diags = []
    run_effects([{"reset_paragraph_panel": True}], {}, store, diagnostics=diags)
    assert diags == []
    assert store.get_panel(PARAGRAPH_PANEL, "left_indent") == 33.0, (
        f"no-document reset rewrote left_indent to {store.get_panel(PARAGRAPH_PANEL, 'left_indent')!r}"
    )
    assert store.get_panel(PARAGRAPH_PANEL, "hyphenate") is True, (
        f"no-document reset rewrote hyphenate to {store.get_panel(PARAGRAPH_PANEL, 'hyphenate')!r}"
    )
    assert store.get_panel(PARAGRAPH_PANEL, "hanging_punctuation") is True


def test_selection_path_resolution_skips_stale_and_surfaces_type_error():
    """LOW 2: out-of-range selection paths are skipped via get_element_opt,
    while malformed non-int paths surface TypeError from apply_to_document,
    selected_wrappers, and _text_selection_facts.
    """
    from document.document import Document, ElementSelection
    from geometry.element import Layer
    from workspace_interpreter.paragraph_law import (
        ParagraphPanelState,
        _text_selection_facts,
        apply_to_document,
        live_values,
        selected_wrappers,
    )

    # Out-of-range layer index (5,) in a one-layer document: no change, no error.
    doc_oob = Document(
        layers=(Layer(children=()),),
        selection=frozenset({ElementSelection.all((5,))}),
    )
    new_doc, changed = apply_to_document(doc_oob, ParagraphPanelState(align_left=False, align_center=True))
    assert changed is False
    assert new_doc == doc_oob
    assert selected_wrappers(doc_oob) == []
    assert _text_selection_facts(doc_oob) == (False, True)
    lv = live_values(doc_oob)
    assert lv["text_selected"] is False
    assert lv["area_text_selected"] is False

    # Malformed selection path ("a",): TypeError must surface from all three functions.
    doc_bad = Document(
        layers=(Layer(children=()),),
        selection=frozenset({ElementSelection.all(("a",))}),
    )
    for label, call in (
        ("apply_to_document", lambda: apply_to_document(doc_bad, ParagraphPanelState())),
        ("selected_wrappers", lambda: selected_wrappers(doc_bad)),
        ("_text_selection_facts", lambda: _text_selection_facts(doc_bad)),
    ):
        try:
            call()
        except TypeError:
            pass
        else:
            raise AssertionError(f"{label} swallowed TypeError on malformed path ('a',)")


def test_alignment_pairs_and_text_align_last_written():
    """Kills mutants P01 and P23: align_center writes text_align_last=None, and
    justify alignments write their exact text_align_last onto the wrapper.
    """
    from workspace_interpreter.paragraph_law import (
        ParagraphPanelState,
        apply_to_document,
        paragraph_align_attrs,
    )

    expected = [
        ("align_left", (None, None)),
        ("align_center", ("center", None)),
        ("align_right", ("right", None)),
        ("justify_left", ("justify", "left")),
        ("justify_center", ("justify", "center")),
        ("justify_right", ("justify", "right")),
        ("justify_all", ("justify", "justify")),
    ]
    for key, want in expected:
        pp = ParagraphPanelState()
        pp.set_field(key, True)
        got = paragraph_align_attrs(pp)
        assert got == want, f"{key}: {got!r} != {want!r}"

    # P01 through apply_to_document: center must leave text_align_last omitted.
    pp_center = ParagraphPanelState()
    pp_center.set_field("align_center", True)
    doc_c, changed_c = apply_to_document(_text_doc(area=True), pp_center)
    assert changed_c is True
    wc = _wrapper_of(doc_c)
    assert wc.text_align == "center"
    assert wc.text_align_last is None

    # P23 through apply_to_document: justify_center must write text_align_last="center".
    pp_jc = ParagraphPanelState()
    pp_jc.set_field("justify_center", True)
    doc_jc, changed_jc = apply_to_document(_text_doc(area=True), pp_jc)
    assert changed_jc is True
    wjc = _wrapper_of(doc_jc)
    assert wjc.text_align == "justify"
    assert wjc.text_align_last == "center"


def test_apply_writes_numbered_list_right_indent_and_space_after():
    """Kills mutants P19, P20, and P21: numbered_list, right_indent, and
    space_after each write their own panel value (distinct from bullets,
    left_indent, and space_before).
    """
    from workspace_interpreter.paragraph_law import (
        ParagraphPanelState,
        apply_to_document,
    )

    pp = ParagraphPanelState()
    pp.set_field("numbered_list", "num-decimal")
    pp.set_field("left_indent", 12.0)
    pp.set_field("right_indent", 24.0)
    pp.set_field("space_before", 4.0)
    pp.set_field("space_after", 9.0)

    doc, changed = apply_to_document(_text_doc(area=True), pp)
    assert changed is True
    w = _wrapper_of(doc)
    assert w.jas_list_style == "num-decimal"
    assert w.jas_left_indent == 12.0
    assert w.jas_right_indent == 24.0
    assert w.jas_space_before == 4.0
    assert w.jas_space_after == 9.0


def test_repair_multiple_corrupt_wrappers_preserves_order_and_all_28_attrs():
    """Kills mutants P13, P15, and P16: repairing two corrupt wrappers in one
    tspan list processes them in reverse index order, and moves both
    jas_hyphenate_capitalized (P15) and jas_auto_leading (P16) onto the fresh
    empty wrapper while clearing them off the demoted body tspan.
    """
    from geometry.tspan import Tspan
    from workspace_interpreter.paragraph_law import ensure_paragraph_wrapper

    # P13: two corrupt wrappers in one element.
    bad0 = Tspan(
        id=1, content="first", jas_role="paragraph",
        text_align="center", jas_left_indent=6.0,
    )
    bad1 = Tspan(
        id=2, content="second", jas_role="paragraph",
        text_align="right", jas_left_indent=14.0,
    )
    tspans = [bad0, bad1]
    idx = ensure_paragraph_wrapper(tspans)
    assert idx == [0, 2], f"unexpected wrapper indices: {idx!r}"
    assert len(tspans) == 4
    assert tspans[0].jas_role == "paragraph" and tspans[0].content == ""
    assert tspans[0].text_align == "center" and tspans[0].jas_left_indent == 6.0
    assert tspans[1].jas_role is None and tspans[1].content == "first"
    assert tspans[1].text_align is None and tspans[1].jas_left_indent is None
    assert tspans[2].jas_role == "paragraph" and tspans[2].content == ""
    assert tspans[2].text_align == "right" and tspans[2].jas_left_indent == 14.0
    assert tspans[3].jas_role is None and tspans[3].content == "second"
    assert tspans[3].text_align is None and tspans[3].jas_left_indent is None

    # P15 (jas_hyphenate_capitalized) and P16 (jas_auto_leading).
    corrupt = Tspan(
        id=10, content="body", jas_role="paragraph",
        jas_auto_leading=1.25,
        jas_hyphenate_capitalized=True,
    )
    repaired = [corrupt]
    ridx = ensure_paragraph_wrapper(repaired)
    assert ridx == [0]
    assert len(repaired) == 2
    assert repaired[0].jas_role == "paragraph" and repaired[0].content == ""
    assert repaired[0].jas_hyphenate_capitalized is True
    assert repaired[0].jas_auto_leading == 1.25
    assert repaired[1].jas_role is None and repaired[1].content == "body"
    assert repaired[1].jas_hyphenate_capitalized is None
    assert repaired[1].jas_auto_leading is None


def test_textpath_selection_apply_and_live_predicates():
    """Kills mutants P25, P26, and P31: a selected TextPath is included in
    apply_to_document (P26), has its updated wrapper written back (P25), and
    counts as text_selected=True with area_text_selected=False (P31).
    """
    from document.document import Document, ElementSelection
    from geometry.element import Layer, TextPath
    from geometry.tspan import Tspan
    from workspace_interpreter.paragraph_law import (
        ParagraphPanelState,
        apply_to_document,
        live_values,
    )

    tp = TextPath(content="along path", tspans=(Tspan(id=0, content="along path"),))
    doc = Document(
        layers=(Layer(children=(tp,)),),
        selection=frozenset({ElementSelection.all((0, 0))}),
    )

    # P31: TextPath is text, not area text.
    lv = live_values(doc)
    assert lv["text_selected"] is True
    assert lv["area_text_selected"] is False

    # P25 & P26: apply_to_document selects TextPath and writes its wrapper back.
    pp = ParagraphPanelState()
    pp.set_field("align_center", True)
    pp.set_field("left_indent", 10.0)
    new_doc, changed = apply_to_document(doc, pp)
    assert changed is True
    updated = new_doc.get_element((0, 0))
    assert isinstance(updated, TextPath)
    wrappers = [t for t in updated.tspans if t.jas_role == "paragraph"]
    assert len(wrappers) == 1
    assert wrappers[0].text_align == "center"
    assert wrappers[0].jas_left_indent == 10.0


def test_sync_from_wrappers_defaults_and_bullet_prefix():
    """Kills mutants P28, P29, and P33: sync_from_wrappers maps absent
    text_align to left (P28), recognizes the 'bullet-' list prefix (P29), and
    maps absent numeric wrapper attributes to 0.0 (P33).
    """
    from geometry.tspan import Tspan
    from workspace_interpreter.paragraph_law import (
        ParagraphPanelState,
        sync_from_wrappers,
    )

    # P28: absent text_align reads "left" (not "center").
    pp_align = ParagraphPanelState(align_left=False, align_right=True)
    sync_from_wrappers(pp_align, [Tspan(jas_role="paragraph", text_align=None)])
    assert pp_align.align_left is True
    assert pp_align.align_center is False
    assert pp_align.align_right is False

    # P29: bullet- list prefix populates bullets and clears numbered_list.
    pp_list = ParagraphPanelState(numbered_list="num-decimal")
    sync_from_wrappers(
        pp_list,
        [Tspan(jas_role="paragraph", jas_list_style="bullet-disc")],
    )
    assert pp_list.bullets == "bullet-disc"
    assert pp_list.numbered_list == ""

    # P33: absent numeric attrs read 0.0 (not 1.0).
    pp_num = ParagraphPanelState(
        left_indent=5.0,
        right_indent=6.0,
        first_line_indent=7.0,
        space_before=8.0,
        space_after=9.0,
    )
    sync_from_wrappers(pp_num, [Tspan(jas_role="paragraph")])
    assert pp_num.left_indent == 0.0
    assert pp_num.right_indent == 0.0
    assert pp_num.first_line_indent == 0.0
    assert pp_num.space_before == 0.0
    assert pp_num.space_after == 0.0


def test_unchanged_apply_pushes_no_undo_step():
    """Kills mutants E08 and S01: applying with no text selected returns False
    and does not call model.edit_document (no undo step pushed).
    """
    from document.document import Document, ElementSelection
    from geometry.element import Layer, Rect
    from geometry.test_json import document_to_test_json
    from workspace_interpreter.effects import apply_paragraph_panel_to_selection
    from workspace_interpreter.paragraph_law import (
        PARAGRAPH_PANEL,
        ParagraphPanelState,
    )
    from workspace_interpreter.state_store import StateStore

    non_text_doc = Document(
        layers=(Layer(children=(Rect(x=0.0, y=0.0, width=20.0, height=10.0),)),),
        selection=frozenset({ElementSelection.all((0, 0))}),
    )

    # E08: apply_paragraph_panel_to_selection must not call model.edit_document.
    model = _FakeModel(non_text_doc)
    store = StateStore()
    store.init_panel(PARAGRAPH_PANEL, {"align_center": True})
    assert apply_paragraph_panel_to_selection(store, _FakeController(model)) is False
    assert model.edits == 0

    # S01: StateStore.apply_paragraph_panel must return False and not call
    # model.edit_document when apply_to_document reports unchanged.
    store2 = StateStore(document=json.loads(document_to_test_json(non_text_doc)))
    held = store2._held_model()
    edit_calls: list = []
    orig_edit = held.edit_document

    def _spy_edit(new_doc):
        edit_calls.append(new_doc)
        return orig_edit(new_doc)

    held.edit_document = _spy_edit
    pp = ParagraphPanelState(align_left=False, align_center=True)
    assert store2.apply_paragraph_panel(pp) is False
    assert edit_calls == []
    assert not held.can_undo
