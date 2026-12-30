"""Shared parity corpus (``test_fixtures/algorithms/copy_selection_transform_and_together.json``)
for Item 300:
(a) ``copy_selection`` converts document-space deltas via ``_document_delta_to_local``;
(b) ``together`` (``moves_on_page``) unwraps ``TransformedElem`` wrappers around scaled live copies.

Twin runners:
- Rust: ``jas_dioxus/src/document/together.rs::copy_selection_transform_and_together_corpus``
- Swift: ``JasSwift/Tests/Document/ScaleWrapCorpusTests.swift::copySelectionTransformAndTogetherCorpus``
"""

from __future__ import annotations

import dataclasses
import json
import os
import sys

import pytest

REPO_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
JAS_DIR = os.path.join(REPO_ROOT, "jas")
if JAS_DIR not in sys.path:
    sys.path.insert(0, JAS_DIR)

from document.controller import Controller, _accumulated_transform
from document.document import ElementSelection, Selection, selection_partial
from document.model import Model
from document.op_apply import op_apply
from geometry.element import aabb_through, control_points
from geometry.live import resolver_from_document
from geometry.svg import document_to_svg, svg_to_document
import workspace_interpreter.effects as effects
from workspace_interpreter.boolean_law import make_compound_shape, release_compound_shape

CORPUS_PATH = os.path.join(
    REPO_ROOT, "test_fixtures", "algorithms", "copy_selection_transform_and_together.json"
)


def _box_on_page(doc, path: tuple[int, ...]) -> tuple[float, float, float, float]:
    elem = doc.get_element(path)
    res = resolver_from_document(doc)
    local = effects._resolved_bounds_with(elem, doc, [res], "geometric_bounds")
    assert local is not None, f"empty bounds at {path}"
    tf = _accumulated_transform(doc, path, include_own=True)
    return aabb_through(local, tf) if tf is not None else local


def test_copy_selection_transform_and_together_corpus():
    with open(CORPUS_PATH, encoding="utf-8") as f:
        data = json.load(f)

    for case in data["copy_cases"]:
        name = case["name"]
        sel_path = tuple(case["select_path"])
        dx, dy = float(case["dx"]), float(case["dy"])
        doc = svg_to_document(case["svg"])
        before = _box_on_page(doc, sel_path)

        m = Model()
        m.set_document_unbracketed(
            dataclasses.replace(doc, selection=Selection([ElementSelection.all(sel_path)]))
        )
        m.begin_txn()
        op_apply(m, {"op": "copy_selection", "dx": dx, "dy": dy})
        m.commit_txn()

        copy_path = sel_path[:-1] + (sel_path[-1] + 1,)
        after = _box_on_page(m.document, copy_path)
        got_dx = after[0] - before[0]
        got_dy = after[1] - before[1]
        assert abs(got_dx - dx) < 1e-3 and abs(got_dy - dy) < 1e-3, (
            f"{name}: copy shifted by ({got_dx:.3f}, {got_dy:.3f}), expected ({dx}, {dy})"
        )

    for case in data["together_cases"]:
        name = case["name"]
        doc = svg_to_document(case["svg"])
        m = Model()
        m.set_document_unbracketed(doc)
        for op in case["setup_ops"]:
            m.begin_txn()
            op_apply(m, op)
            m.commit_txn()

        measure = tuple(case["measure_path"])
        before = _box_on_page(m.document, measure)
        sel = Selection([ElementSelection.all(tuple(p)) for p in case["move_paths"]])
        m.set_document_unbracketed(dataclasses.replace(m.document, selection=sel))
        dx, dy = float(case["dx"]), float(case["dy"])
        m.begin_txn()
        op_apply(m, {"op": "move_selection", "dx": dx, "dy": dy})
        m.commit_txn()

        after = _box_on_page(m.document, measure)
        got_dx = after[0] - before[0]
        got_dy = after[1] - before[1]
        assert abs(got_dx - dx) < 1e-3 and abs(got_dy - dy) < 1e-3, (
            f"{name}: moved by ({got_dx:.3f}, {got_dy:.3f}), expected ({dx}, {dy})"
        )

    # An original that becomes an operand keeps its copies.
    for case in data["make_compound_cases"]:
        name = case["name"]
        doc = svg_to_document(case["svg"])
        assert _box_on_page(doc, tuple(case["path_before"])) == pytest.approx(case["box_before"]), name
        m = Model()
        m.set_document_unbracketed(dataclasses.replace(doc, selection=Selection(
            [ElementSelection.all(tuple(p)) for p in case["select_paths"]])))
        make_compound_shape(m)
        for when, now in (("made", m.document), ("saved and opened", svg_to_document(document_to_svg(m.document)))):
            assert _box_on_page(now, tuple(case["path_after"])) == pytest.approx(case["box_after"]), f"{name}, {when}"
        release_compound_shape(m)
        assert _box_on_page(m.document, tuple(case["path_before"])) == pytest.approx(case["box_before"]), f"{name}, released"


WHOLE_CORPUS_PATH = os.path.join(
    REPO_ROOT, "test_fixtures", "algorithms", "copy_selection_whole.json"
)


def test_copy_selection_whole_corpus():
    with open(WHOLE_CORPUS_PATH, encoding="utf-8") as f:
        data = json.load(f)

    for case in data["cases"]:
        name = case["name"]
        sel_path = tuple(case["select_path"])
        copy_path = sel_path[:-1] + (sel_path[-1] + 1,)
        cps = list(case["partial_cps"])
        dx1, dy1 = float(case["dx1"]), float(case["dy1"])
        dx2, dy2 = float(case["dx2"]), float(case["dy2"])
        doc = svg_to_document(case["svg"])
        orig_elem = doc.get_element(sel_path)

        # Road A: partial selection -> copy(dx1, dy1) -> move(dx2, dy2)
        m_split = Model(document=dataclasses.replace(
            doc, selection=Selection([ElementSelection(sel_path, selection_partial(cps))])
        ))
        c_split = Controller(m_split)
        c_split.copy_selection(dx1, dy1)
        c_split.move_selection(dx2, dy2)
        assert m_split.document.get_element(sel_path) == orig_elem, f"{name}: split moved original"
        copy_split = m_split.document.get_element(copy_path)

        # Road B: partial selection -> copy(dx1 + dx2, dy1 + dy2)
        m_one = Model(document=dataclasses.replace(
            doc, selection=Selection([ElementSelection(sel_path, selection_partial(cps))])
        ))
        c_one = Controller(m_one)
        c_one.copy_selection(dx1 + dx2, dy1 + dy2)
        assert m_one.document.get_element(sel_path) == orig_elem, f"{name}: one moved original"
        copy_one = m_one.document.get_element(copy_path)

        # Road C: whole selection -> copy(dx1 + dx2, dy1 + dy2)
        m_all = Model(document=dataclasses.replace(
            doc, selection=Selection([ElementSelection.all(sel_path)])
        ))
        c_all = Controller(m_all)
        c_all.copy_selection(dx1 + dx2, dy1 + dy2)
        assert m_all.document.get_element(sel_path) == orig_elem, f"{name}: all moved original"
        copy_all = m_all.document.get_element(copy_path)

        assert copy_one == copy_all, f"{name}: partial copy(dx1+dx2) != whole copy: {copy_one!r} vs {copy_all!r}"
        assert type(copy_split) is type(copy_all), (
            f"{name}: copy(dx1)+move(dx2) changed element type: {type(copy_split).__name__} vs {type(copy_all).__name__}"
        )
        cps_split = control_points(copy_split)
        cps_all = control_points(copy_all)
        assert len(cps_split) == len(cps_all), f"{name}: cp count {len(cps_split)} != {len(cps_all)}"
        for i, ((sx, sy), (ax, ay)) in enumerate(zip(cps_split, cps_all)):
            assert abs(sx - ax) < 1e-9 and abs(sy - ay) < 1e-9, (
                f"{name}: cp[{i}] ({sx}, {sy}) != ({ax}, {ay})"
            )
