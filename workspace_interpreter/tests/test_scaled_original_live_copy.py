"""Shared parity corpus (``test_fixtures/algorithms/scaled_original_live_copy.json``)
for Item 263: a live copy follows its original through wrapped scales,
double scale (absorb & nest), scale-then-rotate, Release Transform, undo,
SVG save/open (including legacy child-id files), symbol masters, and
walkers over ``TransformedElem``.

Twin runners:
- Rust: ``jas_dioxus/src/document/op_apply.rs::scaled_original_live_copy_corpus``
- Swift: ``JasSwift/Tests/Document/ScaleWrapCorpusTests.swift::scaledOriginalLiveCopyCorpus``
"""

from __future__ import annotations

import json
import os
import sys

REPO_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
JAS_DIR = os.path.join(REPO_ROOT, "jas")
if JAS_DIR not in sys.path:
    sys.path.insert(0, JAS_DIR)

from document.controller import Controller, _find_element_by_id
from document.dependency_index import dependency_index, orphaned_references
from document.model import Model
from document.op_apply import op_apply
from geometry.element import CompoundShape, ReferenceElem, TransformedElem
from geometry.live import resolver_from_document
from geometry.svg import document_to_svg, svg_to_document
import workspace_interpreter.effects as effects

CORPUS_PATH = os.path.join(
    REPO_ROOT, "test_fixtures", "algorithms", "scaled_original_live_copy.json"
)


def _bbox_of_rings(rings):
    xs = [x for ring in rings for (x, _y) in ring]
    ys = [y for ring in rings for (_x, y) in ring]
    if not xs:
        return None
    return [min(xs), min(ys), max(xs), max(ys)]


def _collect_all_ids(doc) -> list[str]:
    out: list[str] = []

    def walk(e) -> None:
        eid = getattr(e, "id", None)
        if eid:
            out.append(eid)
        for c in getattr(e, "children", ()) or ():
            walk(c)
        if isinstance(e, CompoundShape):
            for o in e.operands:
                walk(o)
        if isinstance(e, TransformedElem):
            walk(e.child)

    for layer in doc.layers:
        walk(layer)
    for master in doc.symbols:
        walk(master)
    return out


def _replay(svg: str, steps: list[dict], *, unwrap_scales: bool = False):
    doc = svg_to_document(svg)
    model = Model()
    model.set_document_unbracketed(doc)

    for step in steps:
        kind = step["kind"]
        if kind == "op":
            op = dict(step["op"])
            if unwrap_scales and op.get("op") == "scale_transform" and op.get("wrap"):
                op["wrap"] = False
            model.begin_txn()
            op_apply(model, op)
            model.commit_txn()
        elif kind == "release_transform":
            Controller(model).release_transform()
        elif kind == "undo":
            model.undo()
        elif kind == "make_symbol":
            Controller(model).make_symbol(
                tuple(step["path"]), step["master_id"], step["ref_id"]
            )
        elif kind == "save_and_open":
            saved = document_to_svg(model.document)
            model.set_document_unbracketed(svg_to_document(saved))
        else:
            return None, f"unknown step kind {kind!r}"
    return model.document, None


def _run_case(case: dict) -> list[str]:
    errs: list[str] = []
    name = case["name"]
    doc, step_err = _replay(case["svg"], case["steps"])
    if step_err is not None:
        errs.append(f"{name}: {step_err}")
        return errs
    checks = case["checks"]

    if "wrapper_at" in checks:
        wchk = checks["wrapper_at"]
        elem = doc.get_element(tuple(wchk["path"]))
        if isinstance(elem, TransformedElem) != wchk["is_transformed"]:
            errs.append(
                f"{name}: is_transformed={isinstance(elem, TransformedElem)} want {wchk['is_transformed']}"
            )
        if getattr(elem, "id", None) != wchk["id"]:
            errs.append(f"{name}: elem.id={getattr(elem, 'id', None)!r} want {wchk['id']!r}")
        if "child_id" in wchk and isinstance(elem, TransformedElem):
            cid = getattr(elem.child, "id", None)
            if cid != wchk["child_id"]:
                errs.append(f"{name}: child.id={cid!r} want {wchk['child_id']!r}")

    if "symbol_master" in checks:
        mchk = checks["symbol_master"]
        matches = [m for m in doc.symbols if getattr(m, "id", None) == mchk["id"]]
        if len(matches) != 1:
            errs.append(f"{name}: symbol master {mchk['id']!r} count={len(matches)}")
        else:
            m = matches[0]
            if isinstance(m, TransformedElem) != mchk["is_transformed"]:
                errs.append(f"{name}: symbol master is_transformed={isinstance(m, TransformedElem)}")
            if "child_id" in mchk and isinstance(m, TransformedElem):
                cid = getattr(m.child, "id", None)
                if cid != mchk["child_id"]:
                    errs.append(f"{name}: symbol master child.id={cid!r} want {mchk['child_id']!r}")

    res = resolver_from_document(doc)
    for key in ("copy_bbox", "copy_bbox_2"):
        if key in checks:
            bchk = checks[key]
            copy = doc.get_element(tuple(bchk["path"]))
            if not isinstance(copy, ReferenceElem):
                errs.append(f"{name}: {key} target is {type(copy).__name__}, not ReferenceElem")
            else:
                got = _bbox_of_rings(copy.evaluate_with(0.1, res, set()))
                want = bchk["bbox"]
                if got is None or any(abs(a - b) > 1e-3 for a, b in zip(got, want)):
                    errs.append(f"{name}: {key} got={got} want={want}")

    idx = dependency_index(doc)
    if "dangling" in checks and idx.dangling != checks["dangling"]:
        errs.append(f"{name}: dangling={idx.dangling!r} want {checks['dangling']!r}")
    if "topo_order" in checks and idx.topo_order != checks["topo_order"]:
        errs.append(f"{name}: topo_order={idx.topo_order!r} want {checks['topo_order']!r}")
    if "cycles" in checks and idx.cycles != checks["cycles"]:
        errs.append(f"{name}: cycles={idx.cycles!r} want {checks['cycles']!r}")
    for fid in checks.get("find_by_id", []):
        if _find_element_by_id(doc, fid) is None:
            errs.append(f"{name}: _find_element_by_id({fid!r}) returned None")
    for target, want_refs in checks.get("rdeps", {}).items():
        got_refs = idx.rdeps.get(target, [])
        if got_refs != want_refs:
            errs.append(f"{name}: rdeps[{target!r}]={got_refs!r} want {want_refs!r}")

    for ochk in checks.get("orphaned", []):
        got = orphaned_references(doc, ochk["delete"])
        if got != ochk["expected"]:
            errs.append(
                f"{name}: orphaned({ochk['delete']})={got!r} want {ochk['expected']!r}"
            )

    if "svg_wrapper_has_id" in checks:
        want_id = checks["svg_wrapper_has_id"]
        saved = document_to_svg(doc)
        token = f'id="{want_id}"'
        count = saved.count(token)
        on_wrapper = any(
            'data-jas-live="transformed"' in line and token in line
            for line in saved.splitlines()
        )
        if count != 1 or not on_wrapper:
            errs.append(
                f"{name}: saved SVG count({token})={count} on_wrapper={on_wrapper}"
            )

    if checks.get("doc_bounds_matches_unwrapped"):
        unwrapped_doc, u_err = _replay(case["svg"], case["steps"], unwrap_scales=True)
        if u_err is not None:
            errs.append(f"{name}: unwrapped replay error {u_err}")
        else:
            got_b = doc.bounds()
            ref_b = unwrapped_doc.bounds()
            if got_b[2] <= 0 or got_b[3] <= 0:
                errs.append(f"{name}: doc.bounds()={got_b} is empty (unwrapped={ref_b})")
            elif any(abs(a - b) > 1e-3 for a, b in zip(got_b, ref_b)):
                errs.append(f"{name}: doc.bounds()={got_b} != unwrapped={ref_b}")
            eff_b = effects._resolved_bounds_with(doc.layers[0], doc, [None], "bounds")
            if eff_b is None or any(abs(a - b) > 1e-3 for a, b in zip(eff_b, ref_b)):
                errs.append(f"{name}: effects._resolved_bounds_with={eff_b} != unwrapped={ref_b}")

    if checks.get("unique_ids"):
        ids = _collect_all_ids(doc)
        dups = sorted({eid for eid in ids if ids.count(eid) > 1})
        if dups:
            errs.append(f"{name}: duplicate ids={dups!r}")

    return errs


def test_scaled_original_live_copy_corpus():
    with open(CORPUS_PATH, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) >= 18
    failures: list[str] = []
    for c in cases:
        failures.extend(_run_case(c))
    assert not failures, f"{len(failures)} failures across {len(cases)} cases:\n" + "\n".join(failures)
