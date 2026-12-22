"""Shared deep-nested-groups SVG flattening corpus
(``test_fixtures/svg_deep_groups/deep_groups.json``) against the Python
reference SVG reader (row 615).

Rust reads the same file in ``jas_dioxus/src/geometry/svg.rs::svg_deep_groups_corpus``
and Swift in ``JasSwift/Tests/Geometry/SvgTests.swift::svgDeepGroupsCorpus``.
"""

from __future__ import annotations

import json
import math
import os

from workspace_interpreter.state_store import _op_layer_on_path

_op_layer_on_path()

import geometry.svg as svg_mod
from geometry.element import Group, Layer, Rect, ReferenceElem, Text, Transform, Visibility

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
FIXTURE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_deep_groups", "deep_groups.json")


def _max_container_depth(doc) -> int:
    best = 0
    stack = [(layer, 1) for layer in doc.layers]
    while stack:
        elem, depth = stack.pop()
        if isinstance(elem, (Layer, Group)):
            if depth > best:
                best = depth
            for child in elem.children:
                stack.append((child, depth + 1))
    return best


def _mul_transform(p: Transform, q: Transform) -> Transform:
    return Transform(
        a=p.a * q.a + p.c * q.b,
        b=p.b * q.a + p.d * q.b,
        c=p.a * q.c + p.c * q.d,
        d=p.b * q.c + p.d * q.d,
        e=p.a * q.e + p.c * q.f + p.e,
        f=p.b * q.e + p.d * q.f + p.f,
    )


def _walk_with_ctm(doc):
    """Yield (elem, cumulative_transform) for every element in doc.layers."""
    out = []
    stack = [(layer, Transform()) for layer in reversed(doc.layers)]
    while stack:
        elem, parent_ctm = stack.pop()
        own = getattr(elem, "transform", None)
        ctm = _mul_transform(parent_ctm, own) if own is not None else parent_ctm
        out.append((elem, ctm))
        if isinstance(elem, (Layer, Group)):
            for child in reversed(elem.children):
                stack.append((child, ctm))
    return out


def _world_rect_bbox(rect: Rect, ctm: Transform):
    pts = [
        (rect.x, rect.y),
        (rect.x + rect.width, rect.y),
        (rect.x, rect.y + rect.height),
        (rect.x + rect.width, rect.y + rect.height),
    ]
    corners = [(ctm.a * x + ctm.c * y + ctm.e, ctm.b * x + ctm.d * y + ctm.f) for x, y in pts]
    xs = [p[0] for p in corners]
    ys = [p[1] for p in corners]
    return min(xs), min(ys), max(xs) - min(xs), max(ys) - min(ys)


def _color_hex(paint) -> str | None:
    if paint is None or getattr(paint, "color", None) is None:
        return None
    h = paint.color.to_hex().lower()
    return h if h.startswith("#") else f"#{h}"


def test_deep_groups_corpus():
    with open(FIXTURE_PATH, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) >= 19

    for case in cases:
        name = case["name"]
        svg = case["svg"]
        doc = svg_mod.svg_to_document(svg)

        got_depth = _max_container_depth(doc)
        assert got_depth <= case["expected_max_depth"], (
            f"{name}: container depth {got_depth} > {case['expected_max_depth']}"
        )
        assert got_depth == case["expected_max_depth"], (
            f"{name}: container depth {got_depth} != expected {case['expected_max_depth']}"
        )

        notice = svg_mod.svg_unread_parts(svg)
        has_deep = "deep_groups" in notice
        assert has_deep == case["expected_notice_deep_groups"], (
            f"{name}: deep_groups notice={has_deep}, expected {case['expected_notice_deep_groups']}"
        )
        if "expected_notice_kinds" in case:
            assert notice == case["expected_notice_kinds"], (
                f"{name}: notice kinds {notice} != expected {case['expected_notice_kinds']}"
            )

        walked = _walk_with_ctm(doc)
        rects = [(e, ctm) for (e, ctm) in walked if isinstance(e, Rect)]
        texts = [(e, ctm) for (e, ctm) in walked if isinstance(e, Text)]

        if "expected_rects" in case:
            exp_rects = case["expected_rects"]
            assert len(rects) == len(exp_rects), f"{name}: rect count {len(rects)} != {len(exp_rects)}"
            for idx, ((r, ctm), exp) in enumerate(zip(rects, exp_rects)):
                if "fill" in exp:
                    assert _color_hex(r.fill) == exp["fill"], f"{name}[{idx}]: fill={_color_hex(r.fill)}"
                if "stroke" in exp:
                    assert _color_hex(r.stroke) == exp["stroke"], f"{name}[{idx}]: stroke={_color_hex(r.stroke)}"
                if "stroke_width_pt" in exp:
                    assert r.stroke is not None
                    assert math.isclose(r.stroke.width, exp["stroke_width_pt"], abs_tol=1e-3), (
                        f"{name}[{idx}]: stroke_width={r.stroke.width}"
                    )
                if "opacity" in exp:
                    assert math.isclose(r.opacity, exp["opacity"], abs_tol=1e-4), (
                        f"{name}[{idx}]: opacity={r.opacity}"
                    )
                if "visibility" in exp:
                    assert r.visibility.name.lower() == exp["visibility"], (
                        f"{name}[{idx}]: visibility={r.visibility}"
                    )
                if "has_mask" in exp:
                    assert (r.mask is not None) == exp["has_mask"], (
                        f"{name}[{idx}]: has_mask={r.mask is not None}, expected {exp['has_mask']}"
                    )
                if "world_x" in exp:
                    wx, wy, ww, wh = _world_rect_bbox(r, ctm)
                    assert math.isclose(wx, exp["world_x"], abs_tol=1e-2), f"{name}[{idx}]: world_x={wx}"
                    assert math.isclose(wy, exp["world_y"], abs_tol=1e-2), f"{name}[{idx}]: world_y={wy}"
                    assert math.isclose(ww, exp["world_w"], abs_tol=1e-2), f"{name}[{idx}]: world_w={ww}"
                    assert math.isclose(wh, exp["world_h"], abs_tol=1e-2), f"{name}[{idx}]: world_h={wh}"

        if "expected_texts" in case:
            exp_texts = case["expected_texts"]
            assert len(texts) == len(exp_texts), f"{name}: text count {len(texts)} != {len(exp_texts)}"
            for idx, ((t, _), exp) in enumerate(zip(texts, exp_texts)):
                assert t.content == exp["content"], f"{name}[{idx}]: content={t.content!r}"
                assert t.font_family == exp["font_family"], f"{name}[{idx}]: font_family={t.font_family!r}"
                assert math.isclose(t.font_size, exp["font_size_pt"], abs_tol=1e-2), (
                    f"{name}[{idx}]: font_size={t.font_size}"
                )
                assert t.font_weight == exp["font_weight"], f"{name}[{idx}]: font_weight={t.font_weight!r}"
                assert t.font_style == exp["font_style"], f"{name}[{idx}]: font_style={t.font_style!r}"

        if "expected_kept_group" in case:
            ekg = case["expected_kept_group"]
            groups = [e for (e, _) in walked if isinstance(e, Group) and e.id == ekg["id"]]
            assert len(groups) == 1, f"{name}: expected kept group id={ekg['id']!r}, found {len(groups)}"
            assert math.isclose(groups[0].opacity, ekg["opacity"], abs_tol=1e-4), (
                f"{name}: kept group opacity={groups[0].opacity}"
            )
            if "has_mask" in ekg:
                assert (groups[0].mask is not None) == ekg["has_mask"], (
                    f"{name}: kept group has_mask={groups[0].mask is not None}, expected {ekg['has_mask']}"
                )

        if "expected_use_target_id" in case:
            tid = case["expected_use_target_id"]
            refs = [e for (e, _) in walked if isinstance(e, ReferenceElem) and e.target == tid]
            sym_ids = {s.id for s in doc.symbols if s.id is not None}
            assert refs, f"{name}: missing ReferenceElem targeting {tid!r}"
            assert tid in sym_ids, f"{name}: target id {tid!r} not found in doc.symbols ({sym_ids})"


def test_deep_groups_10000_open_save_reopen():
    # Row 615: 10,000 nested <g> must open, save, and reopen cleanly without RecursionError.
    n = 10000
    svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200">'
        + '<g transform="translate(0.01, 0)">' * n
        + '<rect x="0" y="0" width="20" height="20" fill="#ff0000"/>'
        + "</g>" * n
        + "</svg>"
    )
    doc = svg_mod.svg_to_document(svg)
    assert _max_container_depth(doc) <= 64
    assert "deep_groups" in svg_mod.svg_unread_parts(svg)

    walked = _walk_with_ctm(doc)
    rects = [(e, ctm) for (e, ctm) in walked if isinstance(e, Rect)]
    assert len(rects) == 1
    wx, wy, ww, wh = _world_rect_bbox(rects[0][0], rects[0][1])
    # 10,000 * 0.01 px = 100 px = 75 pt
    assert math.isclose(wx, 75.0, abs_tol=0.1), f"10k world_x={wx}"
    assert math.isclose(ww, 15.0, abs_tol=0.1), f"10k world_w={ww}"

    saved = svg_mod.document_to_svg(doc)
    assert "deep_groups" not in svg_mod.svg_unread_parts(saved)
    reopened = svg_mod.svg_to_document(saved)
    assert _max_container_depth(reopened) <= 64
    reopened_rects = [(e, ctm) for (e, ctm) in _walk_with_ctm(reopened) if isinstance(e, Rect)]
    assert len(reopened_rects) == 1
    rwx, _, rww, _ = _world_rect_bbox(reopened_rects[0][0], reopened_rects[0][1])
    assert math.isclose(rwx, 75.0, abs_tol=0.2), f"reopened world_x={rwx}"
    assert math.isclose(rww, 15.0, abs_tol=0.1), f"reopened world_w={rww}"

    # Tier-2 at scale: 10,000 non-Tier-1 groups carrying opacity & fill
    op_svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200">'
        + '<g opacity="0.9999" fill="#ff0000">' * n
        + '<rect x="0" y="0" width="20" height="20"/>'
        + "</g>" * n
        + "</svg>"
    )
    op_doc = svg_mod.svg_to_document(op_svg)
    assert _max_container_depth(op_doc) <= 64

    # Deep <g> inside <defs> must also flatten safely
    defs_svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200"><defs>'
        + "<g>" * 1000
        + '<rect id="m" x="0" y="0" width="10" height="10" fill="#ff0000"/>'
        + "</g>" * 1000
        + '</defs><use href="#m"/></svg>'
    )
    defs_doc = svg_mod.svg_to_document(defs_svg)
    assert _max_container_depth(defs_doc) <= 64

    # Row 617: 10,000 nested <a>, <switch>, and <svg> must open, save, and reopen cleanly.
    for tag in ("a", "switch", "svg"):
        c_svg = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200">'
            + f"<{tag}>" * n
            + '<rect x="1" y="1" width="5" height="5" fill="#ff0000"/>'
            + f"</{tag}>" * n
            + "</svg>"
        )
        c_doc = svg_mod.svg_to_document(c_svg)
        assert _max_container_depth(c_doc) <= 64, f"10k <{tag}> depth > 64"
        assert "deep_groups" in svg_mod.svg_unread_parts(c_svg), f"10k <{tag}> missing deep_groups notice"
        c_rects = [e for (e, _) in _walk_with_ctm(c_doc) if isinstance(e, Rect)]
        assert len(c_rects) == 1, f"10k <{tag}> rect count={len(c_rects)}"
        c_saved = svg_mod.document_to_svg(c_doc)
        assert "deep_groups" not in svg_mod.svg_unread_parts(c_saved), f"10k <{tag}> saved still deep"
        c_reopened = svg_mod.svg_to_document(c_saved)
        assert _max_container_depth(c_reopened) <= 64
        assert len([e for (e, _) in _walk_with_ctm(c_reopened) if isinstance(e, Rect)]) == 1


def test_row574_use_chains_and_deep_non_containers_open_save_click():
    """Row 574: deep <use> chains (expanded and live) and 10,000 nested
    non-container XML tags (<defs>, <unknown>, <symbol>, <tspan>) must open,
    save, and hit-test without RecursionError."""
    from workspace_interpreter.doc_primitives import hit_test, hit_test_deep, register_document

    h = '<svg xmlns="http://www.w3.org/2000/svg" width="100pt" height="100pt" viewBox="0 0 100 100">'
    leaf = '<rect x="10" y="10" width="20" height="20" fill="rgb(255,0,0)" stroke="none"/>'
    sib = '<rect x="80" y="80" width="1" height="1" fill="rgb(0,0,255)" stroke="none"/>'

    # 1. 10,000 nested <g> hit-test (open + save + click)
    g10k = h + "<g>" * 10000 + leaf + "</g>" * 10000 + "</svg>"
    doc10k = svg_mod.svg_to_document(g10k)
    assert _max_container_depth(doc10k) <= 64
    register_document(doc10k)
    assert hit_test(15.0, 15.0) is not None
    assert hit_test_deep(15.0, 15.0) is not None

    # 2. Expanded & live <use> chains
    defs_exp = '<g id="v0" opacity="0.999">' + '<g opacity="0.999">' * 45 + leaf + sib + "</g>" * 45 + "</g>"
    for i in range(1, 50):
        defs_exp += f'<g id="v{i}" opacity="0.999">' + '<g opacity="0.999">' * 45 + f'<use href="#v{i - 1}"/>' + sib + "</g>" * 45 + "</g>"
    use_exp = h + f'<defs>{defs_exp}</defs><use href="#v49"/></svg>'

    defs_live = '<g id="s0" opacity="0.999">' + '<g opacity="0.999">' * 58 + leaf + sib + "</g>" * 58 + "</g>"
    for i in range(1, 31):
        defs_live += f'<g id="s{i}" opacity="0.999">' + '<g opacity="0.999">' * 58 + f'<use href="#s{i - 1}"/>' + sib + "</g>" * 58 + "</g>"
    live_use = h + f'<defs>{defs_live}</defs><use href="#s30"/></svg>'

    for label, svg in (("use_expand_opacity", use_exp), ("live_use_1800", live_use)):
        doc = svg_mod.svg_to_document(svg)
        saved = svg_mod.document_to_svg(doc)
        assert saved, f"{label}: empty save"
        register_document(doc)
        assert hit_test(15.0, 15.0) is not None, f"{label}: hit_test missed"
        assert hit_test_deep(15.0, 15.0) is not None, f"{label}: hit_test_deep missed"

    # 3. 10,000 nested non-container tags
    for tag in ("defs", "foo", "symbol"):
        svg = h + f"<{tag}>" * 10000 + leaf + f"</{tag}>" * 10000 + "</svg>"
        doc = svg_mod.svg_to_document(svg)
        assert svg_mod.document_to_svg(doc)
    tspan_svg = h + "<text>" + "<tspan>" * 10000 + "hi" + "</tspan>" * 10000 + "</text></svg>"
    tdoc = svg_mod.svg_to_document(tspan_svg)
    assert svg_mod.document_to_svg(tdoc)
