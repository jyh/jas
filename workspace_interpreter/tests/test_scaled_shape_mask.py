"""Shared parity tests for Item 319: scaled shape and its mask.

Reads ``test_fixtures/algorithms/scaled_shape_mask.json``, mirrored in:
- Rust: ``jas_dioxus/src/geometry/svg.rs::scaled_shape_mask_corpus``
- Swift: ``JasSwift/Tests/Geometry/ScaledShapeMaskTests.swift``
"""

from __future__ import annotations

import json
import os
import re
import xml.etree.ElementTree as ET

import pytest

from workspace_interpreter.state_store import _op_layer_on_path

_op_layer_on_path()

from document.op_apply import wrap_scale_over_paths
from geometry.element import Transform
from geometry.svg import document_to_svg, svg_to_document
from geometry.test_json import document_to_test_json, test_json_to_document

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
CORPUS_PATH = os.path.join(REPO_ROOT, "test_fixtures", "algorithms", "scaled_shape_mask.json")


def _load_fixture() -> dict:
    with open(CORPUS_PATH, encoding="utf-8") as f:
        return json.load(f)


def _strip_ns(tag: str) -> str:
    return tag.split("}", 1)[1] if "}" in tag else tag


def _find_mask_and_helpers(svg: str):
    root = ET.fromstring(svg)
    mask_el = None
    for el in root.iter():
        if _strip_ns(el.tag) == "mask" and el.get("id") == "jas-m1":
            mask_el = el
            break
    assert mask_el is not None, f"expected <mask id=\"jas-m1\"> in SVG:\n{svg}"
    unlink_transforms: list[str] = []
    bbox_rects: list[tuple[float, float, float, float]] = []
    for el in mask_el.iter():
        helper = el.get("data-jas-mask-helper")
        if helper == "unlink":
            unlink_transforms.append(el.get("transform", ""))
        elif helper == "bbox" and _strip_ns(el.tag) == "rect":
            bbox_rects.append((
                float(el.get("x", "0")),
                float(el.get("y", "0")),
                float(el.get("width", "0")),
                float(el.get("height", "0")),
            ))
    box = (
        float(mask_el.get("x", "0")),
        float(mask_el.get("y", "0")),
        float(mask_el.get("width", "0")),
        float(mask_el.get("height", "0")),
    )
    return box, unlink_transforms, bbox_rects


def _parse_matrix_nums(s: str) -> list[float]:
    m = re.fullmatch(r"\s*matrix\(\s*([^)]+)\s*\)\s*", s)
    assert m is not None, f"expected matrix(...), got {s!r}"
    nums = [float(x) for x in re.split(r"[\s,]+", m.group(1).strip())]
    assert len(nums) == 6, f"expected 6 matrix numbers, got {nums!r}"
    return nums


_FIXTURE = _load_fixture()


@pytest.mark.parametrize("case", _FIXTURE["wrap_cases"], ids=lambda c: c["name"])
def test_scaled_shape_mask_wrap_case(case: dict):
    doc = test_json_to_document(json.dumps(case["document"]))
    paths = [tuple(p) for p in case["paths"]]
    m = case["matrix"]
    matrix = Transform(a=m["a"], b=m["b"], c=m["c"], d=m["d"], e=m["e"], f=m["f"])
    corners = tuple(case["corners"]) if case["corners"] is not None else None
    out = wrap_scale_over_paths(doc, paths, matrix, case["scale_strokes"], corners)
    got = json.loads(document_to_test_json(out))
    assert got == case["expected"], f"{case['name']}: wrapped document mismatch"


@pytest.mark.parametrize("case", _FIXTURE["svg_mask_cases"], ids=lambda c: c["name"])
def test_scaled_shape_mask_svg_case(case: dict):
    doc = test_json_to_document(json.dumps(case["document"]))
    svg = document_to_svg(doc)
    (mx, my, mw, mh), unlink_tfs, bbox_rects = _find_mask_and_helpers(svg)

    exp_unlink = case["expect_unlink_matrix_px"]
    if exp_unlink is None:
        assert not unlink_tfs, f"{case['name']}: expected no unlink helper, got {unlink_tfs}"
    else:
        assert len(unlink_tfs) == 1, (
            f"{case['name']}: expected 1 unlink helper, got {unlink_tfs!r}"
        )
        got_m = _parse_matrix_nums(unlink_tfs[0])
        for idx, (gv, ev) in enumerate(zip(got_m, exp_unlink)):
            assert abs(gv - ev) <= 1e-3, (
                f"{case['name']}: unlink matrix[{idx}]={gv}, expected {ev} (raw={unlink_tfs[0]!r})"
            )

    cov = case["expect_mask_covers_px"]
    if cov is not None:
        x0, y0, x1, y1 = cov
        assert mx <= x0 + 0.05, f"{case['name']}: mask x={mx} > expected x0={x0}"
        assert my <= y0 + 0.05, f"{case['name']}: mask y={my} > expected y0={y0}"
        assert mx + mw >= x1 - 0.05, f"{case['name']}: mask x+w={mx + mw} < expected x1={x1}"
        assert my + mh >= y1 - 0.05, f"{case['name']}: mask y+h={my + mh} < expected y1={y1}"

    exp_hole = case["expect_bbox_hole_rect_px"]
    if exp_hole is not None:
        assert len(bbox_rects) == 1, f"{case['name']}: expected 1 bbox hole rect, got {bbox_rects}"
        rx, ry, rw, rh = bbox_rects[0]
        for label, got_v, exp_v in zip(("x", "y", "w", "h"), (rx, ry, rw, rh), exp_hole):
            assert abs(got_v - exp_v) <= 0.05, (
                f"{case['name']}: reveal hole {label}={got_v}, expected {exp_v}"
            )

    # Round-trip check: opening the saved SVG restores the exact mask flags and subtree.
    exp_rt = case["expect_roundtrip_mask"]
    if exp_rt is not None:
        reopened = svg_to_document(svg)
        if case.get("mask_on_layer"):
            orig_mask = doc.layers[0].mask
            back_mask = reopened.layers[0].mask
        else:
            orig_mask = doc.layers[0].children[0].mask
            back_mask = reopened.layers[0].children[0].mask
        assert orig_mask is not None and back_mask is not None, f"{case['name']}: mask lost on round-trip"
        assert back_mask.clip == exp_rt["clip"]
        assert back_mask.invert == exp_rt["invert"]
        assert back_mask.linked == exp_rt["linked"]
        assert type(back_mask.subtree) is type(orig_mask.subtree), (
            f"{case['name']}: round-trip mask subtree changed type "
            f"{type(orig_mask.subtree).__name__} -> {type(back_mask.subtree).__name__}"
        )
