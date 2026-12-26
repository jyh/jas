"""Cross-language fixture runner for EDIT_SEMANTICS_FREEZE §3.4 COMPOSE:
reparenting preserves on-page geometry for moved elements and live copies."""
from __future__ import annotations

import json
import os
import sys

import pytest

_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
if os.path.join(_ROOT, "jas") not in sys.path:
    sys.path.insert(0, os.path.join(_ROOT, "jas"))

from document.model import Model
from document.op_apply import op_apply
from geometry.element import ReferenceElem, Transform
from geometry.test_json import test_json_to_document

_FIXTURE = os.path.join(_ROOT, "test_fixtures", "algorithms", "reparent_compose_transform.json")


def _load_cases():
    with open(_FIXTURE, encoding="utf-8") as f:
        return json.load(f)["cases"]


def _index_by_id(doc):
    """Map element id -> (element, ancestor_frame)."""
    out = {}
    ident = Transform()

    def walk(elem, frame):
        eid = getattr(elem, "id", None)
        if eid is not None:
            out[eid] = (elem, frame)
        own = getattr(elem, "transform", None)
        child_frame = frame.multiply(own) if own is not None else frame
        for child in getattr(elem, "children", None) or ():
            walk(child, child_frame)
        for op_elem in getattr(elem, "operands", None) or ():
            walk(op_elem, child_frame)
        inner = getattr(elem, "child", None)
        if inner is not None:
            walk(inner, child_frame)
        mask = getattr(elem, "mask", None)
        if mask is not None and mask.subtree is not None:
            m_frame = child_frame if mask.linked else frame.multiply(mask.unlink_transform or ident)
            walk(mask.subtree, m_frame)

    for layer in doc.layers:
        walk(layer, ident)
    for sym in getattr(doc, "symbols", ()) or ():
        walk(sym, ident)
    return out


def _effective_page_transform(by_id, eid, seen=None):
    """Effective page-space transform applied to the underlying target's local geometry."""
    if seen is None:
        seen = set()
    assert eid not in seen, f"cycle in reference chain at {eid}"
    seen.add(eid)
    elem, frame = by_id[eid]
    own = getattr(elem, "transform", None) or Transform()
    cur = frame.multiply(own)
    if isinstance(elem, ReferenceElem):
        inst = elem.instance_transform or Transform()
        target_elem, _ = by_id[elem.target]
        t_own = getattr(target_elem, "transform", None) or Transform()
        if isinstance(target_elem, ReferenceElem):
            # Drawn target chain uses target's own transform (NOT target's ancestor frame)
            sub = _drawn_chain_transform(by_id, elem.target, seen)
            return cur.multiply(inst).multiply(sub)
        return cur.multiply(inst).multiply(t_own)
    return cur


def _drawn_chain_transform(by_id, eid, seen):
    assert eid not in seen
    seen.add(eid)
    elem, _ = by_id[eid]
    own = getattr(elem, "transform", None) or Transform()
    if isinstance(elem, ReferenceElem):
        inst = elem.instance_transform or Transform()
        return own.multiply(inst).multiply(_drawn_chain_transform(by_id, elem.target, seen))
    return own


def _assert_tf_close(got, want, label):
    if want is None:
        assert got is None, f"{label}: expected None, got {got}"
        return
    assert got is not None, f"{label}: expected {want}, got None"
    got_vals = (got.a, got.b, got.c, got.d, got.e, got.f)
    for idx, (g, w) in enumerate(zip(got_vals, want)):
        assert abs(g - w) <= 1e-6 * max(1.0, abs(w)), (
            f"{label}: field[{idx}] got {g}, want {w} (full got={got_vals}, want={want})"
        )


@pytest.mark.parametrize("case", _load_cases(), ids=lambda c: c["name"])
def test_reparent_compose_transform_case(case):
    doc_before = test_json_to_document(json.dumps(case["doc"]))
    before_index = _index_by_id(doc_before)

    model = Model()
    model.set_document_unbracketed(doc_before)
    model.begin_txn()
    op_apply(model, case["op"])
    model.commit_txn()

    doc_after = model.document
    after_index = _index_by_id(doc_after)

    for eid, want_tf in case["expect_transforms"].items():
        assert eid in after_index, f"{case['name']}: element {eid!r} missing after op"
        elem, _ = after_index[eid]
        _assert_tf_close(elem.transform, want_tf, f"{case['name']}:{eid}.transform")

    for eid, want_ut in case.get("expect_unlink_transforms", {}).items():
        elem, _ = after_index[eid]
        assert elem.mask is not None, f"{case['name']}:{eid} missing mask"
        _assert_tf_close(
            elem.mask.unlink_transform, want_ut, f"{case['name']}:{eid}.mask.unlink_transform"
        )

    for eid in case.get("check_page_invariance", []):
        p_before = _effective_page_transform(before_index, eid)
        p_after = _effective_page_transform(after_index, eid)
        _assert_tf_close(
            p_after,
            [p_before.a, p_before.b, p_before.c, p_before.d, p_before.e, p_before.f],
            f"{case['name']}:{eid} page invariance",
        )
