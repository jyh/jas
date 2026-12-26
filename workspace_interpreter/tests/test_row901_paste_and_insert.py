"""Shared parity tests for Row 901 (Order 351):
(a) live copy pasted with its original into a transformed layer (Copy-written payload),
(b) plain text pasted into a transformed layer lands in page space,
(d) insert_element_at into a scale wrapper leaves selection and wrapper untouched.
Mirrors Rust `op_apply::scale_wrap_corpus_tests::row901_paste_and_insert_corpus` and
Swift `UngroupOwnParentTests.row901PasteAndInsertCorpus`."""

from __future__ import annotations

import dataclasses
import json
from pathlib import Path

from workspace_interpreter.state_store import _op_layer_on_path

_op_layer_on_path()

from document.document import Document, ElementSelection, Selection
from document.model import Model
from document.op_apply import insert_element_at, paste_clipboard_text_into
from geometry.element import Layer, Rect, ReferenceElem, Text, Transform
from geometry.svg import svg_to_document

FIXTURE = (
    Path(__file__).resolve().parents[2]
    / "test_fixtures"
    / "algorithms"
    / "row901_paste_and_insert.json"
)


def _approx_tf(a: Transform, b: Transform, tol: float = 1e-6) -> bool:
    return (
        abs(a.a - b.a) <= tol
        and abs(a.b - b.b) <= tol
        and abs(a.c - b.c) <= tol
        and abs(a.d - b.d) <= tol
        and abs(a.e - b.e) <= tol
        and abs(a.f - b.f) <= tol
    )


def test_row901_paste_and_insert_corpus():
    data = json.loads(FIXTURE.read_text(encoding="utf-8"))
    payload = data["a_copy_and_original_payload_svg"]
    dx_copy, dy_copy = data["a_expected_copy_offset_pt"]
    want_copy_page = Transform(a=1.0, b=0.0, c=0.0, d=1.0, e=dx_copy, f=dy_copy)
    plain_text = data["b_plain_text"]
    offset = float(data["b_offset"])

    # (a) Live copy pasted WITH its original into transformed layers.
    # Payload comes from our own Copy so <use> parses as ReferenceElem, not an opened rect.
    for entry in data["layer_transforms"]:
        name = entry["name"]
        m = entry["matrix"]
        ltf = Transform(a=m[0], b=m[1], c=m[2], d=m[3], e=m[4], f=m[5])
        dst = Document(layers=(Layer(name="L", children=(), transform=ltf),))
        pasted = paste_clipboard_text_into(dst, payload, offset, False)
        assert pasted is not None, f"901(a) {name}: paste returned None"
        kids = pasted.layers[0].children
        assert len(kids) == 2, f"901(a) {name}: expected 2 children, got {len(kids)}"
        orig, copy = kids[0], kids[1]
        assert isinstance(orig, Rect) and orig.id == "orig", f"901(a) {name}: orig={orig}"
        assert isinstance(copy, ReferenceElem) and copy.target == "orig", (
            f"901(a) {name}: copy must stay ReferenceElem, got {type(copy).__name__}"
        )
        t_orig = orig.transform or Transform()
        t_copy = copy.transform or Transform()
        i_copy = copy.instance_transform or Transform()
        orig_page = ltf.multiply(t_orig)
        copy_page = ltf.multiply(t_copy).multiply(i_copy).multiply(t_orig)
        assert _approx_tf(orig_page, Transform()), f"901(a) {name}: orig page tf={orig_page}"
        assert _approx_tf(copy_page, want_copy_page), (
            f"901(a) {name}: copy page tf={copy_page} != {want_copy_page}"
        )

    # (b) Plain text pasted into a plain layer (control) vs transformed layers.
    plain_dst = Document(layers=(Layer(name="L", children=()),))
    p_plain = paste_clipboard_text_into(plain_dst, plain_text, offset, False)
    assert p_plain is not None
    t_plain = p_plain.layers[0].children[0]
    assert isinstance(t_plain, Text) and t_plain.transform is None

    for entry in data["layer_transforms"]:
        name = entry["name"]
        m = entry["matrix"]
        ltf = Transform(a=m[0], b=m[1], c=m[2], d=m[3], e=m[4], f=m[5])
        dst = Document(layers=(Layer(name="L", children=(), transform=ltf),))
        pasted = paste_clipboard_text_into(dst, plain_text, offset, False)
        assert pasted is not None, f"901(b) {name}: paste returned None"
        elem = pasted.layers[0].children[0]
        assert isinstance(elem, Text), f"901(b) {name}: expected Text, got {type(elem)}"
        assert elem.transform is not None, (
            f"901(b) {name}: plain text in transformed layer has transform=None (in layer space)"
        )
        page_tf = ltf.multiply(elem.transform)
        assert _approx_tf(page_tf, Transform()), (
            f"901(b) {name}: L * text.transform = {page_tf} != identity"
        )

    # (d) insert_element_at into a scale wrapper leaves selection and wrapper untouched;
    # control: inserting into a normal Group shifts selection [0,0,0] -> [0,0,1].
    w_doc = svg_to_document(data["d_insert_into_wrapper_svg"])
    w_doc = dataclasses.replace(w_doc, selection=Selection.of([ElementSelection.all((0, 0, 0))]))
    w_model = Model(document=w_doc)
    insert_element_at(w_model, (0, 0), 0, Rect(x=5.0, y=5.0, width=5.0, height=5.0, id="extra"))
    w_sel = sorted(es.path for es in w_model.document.selection)
    assert w_sel == [(0, 0, 0)], f"901(d) wrapper selection shifted: {w_sel}"
    assert w_model.document.layers[0].children[0].child.id == "inner"

    g_doc = svg_to_document(data["d_insert_into_group_svg"])
    g_doc = dataclasses.replace(g_doc, selection=Selection.of([ElementSelection.all((0, 0, 0))]))
    g_model = Model(document=g_doc)
    insert_element_at(g_model, (0, 0), 0, Rect(x=5.0, y=5.0, width=5.0, height=5.0, id="extra"))
    g_sel = sorted(es.path for es in g_model.document.selection)
    assert g_sel == [(0, 0, 1)], f"901(d) group control selection: {g_sel}"
    assert g_model.document.layers[0].children[0].children[0].id == "extra"
