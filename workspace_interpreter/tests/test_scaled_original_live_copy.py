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

from document.controller import Controller
from document.dependency_index import dependency_index, orphaned_references
from document.model import Model
from document.op_apply import op_apply
from geometry.element import ReferenceElem, TransformedElem
from geometry.live import resolver_from_document
from geometry.svg import document_to_svg, svg_to_document

CORPUS_PATH = os.path.join(
    REPO_ROOT, "test_fixtures", "algorithms", "scaled_original_live_copy.json"
)


def _bbox_of_rings(rings):
    xs = [x for ring in rings for (x, _y) in ring]
    ys = [y for ring in rings for (_x, y) in ring]
    if not xs:
        return None
    return [min(xs), min(ys), max(xs), max(ys)]


def _run_case(case: dict) -> list[str]:
    errs: list[str] = []
    name = case["name"]
    doc = svg_to_document(case["svg"])
    model = Model()
    model.set_document_unbracketed(doc)

    for step in case["steps"]:
        kind = step["kind"]
        if kind == "op":
            model.begin_txn()
            op_apply(model, step["op"])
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
            errs.append(f"{name}: unknown step kind {kind!r}")
            return errs

    doc = model.document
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

    return errs


def test_scaled_original_live_copy_corpus():
    with open(CORPUS_PATH, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) >= 13
    failures: list[str] = []
    for c in cases:
        failures.extend(_run_case(c))
    assert not failures, f"{len(failures)} failures across {len(cases)} cases:\n" + "\n".join(failures)
