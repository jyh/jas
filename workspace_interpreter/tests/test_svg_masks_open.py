"""Shared SVG <mask> import tests (row 607 PR B).

Reads ``test_fixtures/svg_masks/masks_open.json``. Mirrors Rust
``svg_masks_open_corpus`` and Swift ``svgMasksOpenCorpus``.
"""

import json
import os
import sys

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(REPO_ROOT, "jas"))

from geometry.element import BlendMode, Ellipse, Group, Layer, Path, Rect
from geometry.svg import document_to_svg, svg_to_document, svg_unread_parts

FIXTURE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_masks", "masks_open.json")
SAVE_CHROME_FIXTURE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_masks", "masks_save_chrome.json")
ALPHA_FIXTURE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_masks", "mask_type_alpha.json")


def _find_with_parent(nodes, target_id, parent=None):
    for n in nodes:
        if getattr(n, "id", None) == target_id:
            return n, parent
        if isinstance(n, (Layer, Group)):
            found, p = _find_with_parent(n.children, target_id, n)
            if found is not None:
                return found, p
    return None, None


def _kind(elem):
    if isinstance(elem, Rect):
        return "rect"
    if isinstance(elem, Ellipse):
        return "ellipse"
    if isinstance(elem, Path):
        return "path"
    if isinstance(elem, Group):
        return "group"
    if isinstance(elem, Layer):
        return "layer"
    return type(elem).__name__.lower()


def test_svg_masks_open_corpus():
    with open(FIXTURE_PATH, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["mask_cases"]
    assert len(cases) >= 12

    for c in cases:
        name = c["name"]
        doc = svg_to_document(c["svg"])
        elem, parent = _find_with_parent(doc.layers, c["target_id"])
        assert elem is not None, f"{name}: target id={c['target_id']} not found"
        mask = getattr(elem, "mask", None)
        assert mask is not None, f"{name}: element mask missing"
        assert mask.clip is True and mask.invert is False and mask.disabled is False and mask.linked is True, (
            f"{name}: unexpected mask flags {mask}"
        )
        sub = mask.subtree
        assert _kind(sub) == c["expect_subtree_kind"], (
            f"{name}: subtree kind={_kind(sub)}, expected {c['expect_subtree_kind']}"
        )

        if "expect_leaf_fill_rgb" in c:
            fill = getattr(sub, "fill", None)
            assert fill is not None, f"{name}: mask leaf missing fill"
            r, g, b, _ = fill.color.to_rgba()
            got = [round(r * 255), round(g * 255), round(b * 255)]
            assert got == c["expect_leaf_fill_rgb"], f"{name}: fill={got}, expected {c['expect_leaf_fill_rgb']}"

        if "expect_leaf_alpha" in c:
            fill = getattr(sub, "fill", None)
            assert fill is not None, f"{name}: mask leaf missing fill"
            eff_a = fill.opacity * sub.opacity
            assert abs(eff_a - c["expect_leaf_alpha"]) < 1e-3, (
                f"{name}: alpha={eff_a}, expected {c['expect_leaf_alpha']}"
            )

        if "expect_child_count" in c:
            assert isinstance(sub, Group), f"{name}: expected Group"
            assert len(sub.children) == c["expect_child_count"], (
                f"{name}: child count={len(sub.children)}, expected {c['expect_child_count']}"
            )

        if "expect_subtree_transform" in c:
            tf = sub.transform
            assert tf is not None, f"{name}: subtree transform missing"
            got_tf = [tf.a, tf.b, tf.c, tf.d, tf.e, tf.f]
            for i, (gv, wv) in enumerate(zip(got_tf, c["expect_subtree_transform"])):
                assert abs(gv - wv) < 1e-3, f"{name}: tf[{i}]={gv}, expected {wv}"

        if c.get("expect_subtree_no_transform"):
            assert sub.transform is None, f"{name}: expected subtree.transform=None, got {sub.transform}"

        if c.get("expect_inner_child_has_mask"):
            assert isinstance(sub, Group) and len(sub.children) >= 1, f"{name}: expected non-empty Group for inner child"
            assert getattr(sub.children[0], "mask", None) is not None, f"{name}: inner child mask missing"

        if "expect_inner_child_transform" in c:
            assert isinstance(sub, Group) and len(sub.children) >= 1, f"{name}: expected non-empty Group for inner child"
            itf = sub.children[0].transform
            assert itf is not None, f"{name}: inner child transform missing"
            got_itf = [itf.a, itf.b, itf.c, itf.d, itf.e, itf.f]
            for i, (gv, wv) in enumerate(zip(got_itf, c["expect_inner_child_transform"])):
                assert abs(gv - wv) < 1e-3, f"{name}: inner_tf[{i}]={gv}, expected {wv}"

        if "expect_crop_rect" in c:
            crop = getattr(sub, "mask", None)
            assert crop is not None, f"{name}: mask crop region missing on subtree"
            assert isinstance(crop.subtree, Rect), f"{name}: crop subtree expected Rect, got {type(crop.subtree)}"
            got_r = [crop.subtree.x, crop.subtree.y, crop.subtree.width, crop.subtree.height]
            for i, (gv, wv) in enumerate(zip(got_r, c["expect_crop_rect"])):
                assert abs(gv - wv) < 1e-3, f"{name}: crop[{i}]={gv}, expected {wv}"

        if c.get("expect_wrapped_in_group_without_id"):
            assert isinstance(parent, Group), f"{name}: expected outer Group wrapper, got {type(parent)}"
            assert parent.id is None, f"{name}: outer Group must have id=None"
            assert parent.mask is not None, f"{name}: outer Group missing mask"
            psub = parent.mask.subtree
            assert _kind(psub) == c["expect_outer_mask_kind"], (
                f"{name}: outer mask kind={_kind(psub)}"
            )
            if "expect_outer_leaf_fill_rgb" in c:
                pfill = getattr(psub, "fill", None)
                assert pfill is not None
                r, g, b, _ = pfill.color.to_rgba()
                got = [round(r * 255), round(g * 255), round(b * 255)]
                assert got == c["expect_outer_leaf_fill_rgb"], (
                    f"{name}: outer fill={got}, expected {c['expect_outer_leaf_fill_rgb']}"
                )


def test_svg_masks_save_chrome_corpus():
    with open(SAVE_CHROME_FIXTURE_PATH, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) >= 8

    for c in cases:
        name = c["name"]
        doc = svg_to_document(c["svg"])
        saved = document_to_svg(doc)
        assert svg_unread_parts(saved) == [], (
            f"{name}: saved SVG produced unread parts {svg_unread_parts(saved)}\n{saved}"
        )
        for needle in c["expect_must_contain"]:
            assert needle in saved, f"{name}: saved SVG missing `{needle}`:\n{saved}"
        for needle in c["expect_must_not_contain"]:
            assert needle not in saved, f"{name}: saved SVG unexpectedly contains `{needle}`:\n{saved}"

        reopened = svg_to_document(saved)
        if c.get("in_symbols"):
            elem = next((m for m in reopened.symbols if getattr(m, "id", None) == c["target_id"]), None)
        else:
            elem, _ = _find_with_parent(reopened.layers, c["target_id"])
        assert elem is not None, f"{name}: target id={c['target_id']} not found after round-trip"
        mask = getattr(elem, "mask", None)
        assert mask is not None, f"{name}: mask missing after round-trip"
        assert mask.clip is c["expect_clip"], f"{name}: clip={mask.clip}"
        assert mask.invert is c["expect_invert"], f"{name}: invert={mask.invert}"
        assert mask.disabled is c["expect_disabled"], f"{name}: disabled={mask.disabled}"
        assert mask.linked is c["expect_linked"], f"{name}: linked={mask.linked}"
        if "expect_unlink_transform" in c:
            ut = mask.unlink_transform
            assert ut is not None, f"{name}: unlink_transform missing"
            got_ut = [ut.a, ut.b, ut.c, ut.d, ut.e, ut.f]
            for i, (gv, wv) in enumerate(zip(got_ut, c["expect_unlink_transform"])):
                assert abs(gv - wv) < 1e-3, f"{name}: unlink_transform[{i}]={gv}, expected {wv}"
        else:
            assert mask.unlink_transform is None, f"{name}: expected no unlink_transform"
        sub = mask.subtree
        assert _kind(sub) == c["expect_subtree_kind"], f"{name}: subtree kind={_kind(sub)}"
        if "expect_subtree_rect" in c:
            assert isinstance(sub, Rect), f"{name}: expected Rect subtree"
            got_r = [sub.x, sub.y, sub.width, sub.height]
            for i, (gv, wv) in enumerate(zip(got_r, c["expect_subtree_rect"])):
                assert abs(gv - wv) < 1e-3, f"{name}: rect[{i}]={gv}, expected {wv}"
        if c.get("expect_subtree_has_no_transform"):
            assert sub.transform is None, f"{name}: subtree must not absorb undo transform"


def _all_blend_normal(elem) -> bool:
    if getattr(elem, "blend_mode", BlendMode.NORMAL) != BlendMode.NORMAL:
        return False
    if isinstance(elem, (Group, Layer)):
        return all(_all_blend_normal(c) for c in elem.children)
    return True


def test_mask_type_alpha_corpus():
    with open(ALPHA_FIXTURE_PATH, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["mask_alpha_cases"]
    assert len(cases) >= 24

    for c in cases:
        name = c["name"]
        svg = c["svg"]
        got_unread = svg_unread_parts(svg)
        assert got_unread == c["expect_unread"], (
            f"{name}: unread={got_unread}, expected {c['expect_unread']}"
        )
        if "target_id" not in c:
            continue
        doc = svg_to_document(svg)
        elem, _ = _find_with_parent(doc.layers, c["target_id"])
        assert elem is not None, f"{name}: target id={c['target_id']} not found"
        mask = getattr(elem, "mask", None)
        assert mask is not None, f"{name}: element mask missing"
        sub = mask.subtree
        if c.get("expect_fill_gradient_white"):
            fg = getattr(sub, "fill_gradient", None)
            assert fg is not None and len(fg.stops) >= 2, f"{name}: fill_gradient missing"
            assert all(st.color.lower() == "#ffffff" for st in fg.stops), (
                f"{name}: non-white fill_gradient stops {[st.color for st in fg.stops]}"
            )
            if "expect_fill_stop_opacity_endpoints" in c:
                w0, w1 = c["expect_fill_stop_opacity_endpoints"]
                assert abs(fg.stops[0].opacity - w0) < 1e-3 and abs(fg.stops[-1].opacity - w1) < 1e-3, (
                    f"{name}: fill stop endpoint opacities={[fg.stops[0].opacity, fg.stops[-1].opacity]}, expected {[w0, w1]}"
                )
        if c.get("expect_stroke_gradient_white"):
            sg = getattr(sub, "stroke_gradient", None)
            assert sg is not None and len(sg.stops) >= 2, f"{name}: stroke_gradient missing"
            assert all(st.color.lower() == "#ffffff" for st in sg.stops), (
                f"{name}: non-white stroke_gradient stops {[st.color for st in sg.stops]}"
            )
            if "expect_stroke_stop_opacity_endpoints" in c:
                w0, w1 = c["expect_stroke_stop_opacity_endpoints"]
                assert abs(sg.stops[0].opacity - w0) < 1e-3 and abs(sg.stops[-1].opacity - w1) < 1e-3, (
                    f"{name}: stroke stop endpoint opacities={[sg.stops[0].opacity, sg.stops[-1].opacity]}, expected {[w0, w1]}"
                )
        if "expect_leaf_fill_rgb" in c:
            fill = getattr(sub, "fill", None)
            assert fill is not None, f"{name}: mask leaf missing fill"
            r, g, b, _ = fill.color.to_rgba()
            got = [round(r * 255), round(g * 255), round(b * 255)]
            assert got == c["expect_leaf_fill_rgb"], (
                f"{name}: fill={got}, expected {c['expect_leaf_fill_rgb']}"
            )
        if "expect_leaf_alpha" in c:
            fill = getattr(sub, "fill", None)
            assert fill is not None, f"{name}: mask leaf missing fill"
            eff_a = fill.opacity * sub.opacity
            assert abs(eff_a - c["expect_leaf_alpha"]) < 1e-3, (
                f"{name}: alpha={eff_a}, expected {c['expect_leaf_alpha']}"
            )
        if c.get("expect_all_blend_normal"):
            assert _all_blend_normal(sub), f"{name}: non-normal blend_mode inside alpha mask"


def test_css_only_attrs_corpus():
    """Shared Item 281 corpus (test_fixtures/svg_save/css_only_attrs.json)."""
    p = os.path.join(REPO_ROOT, "test_fixtures", "svg_save", "css_only_attrs.json")
    with open(p, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["cases"]
    assert len(cases) >= 20
    for c in cases:
        name = c["name"]
        doc = svg_to_document(c["svg"])
        saved = document_to_svg(doc)
        for r in c.get("require_saved", []):
            assert r in saved, f"{name}: saved missing {r!r}:\n{saved}"
        for fstr in c.get("forbid_saved", []):
            assert fstr not in saved, f"{name}: saved contains forbidden {fstr!r}:\n{saved}"
        if c.get("check_idempotent"):
            saved2 = document_to_svg(svg_to_document(saved))
            assert saved == saved2, f"{name}: round-trip not idempotent"
        if "expect_blend_mode" in c:
            first = doc.layers[0].children[0]
            assert first.blend_mode.value == c["expect_blend_mode"], f"{name}: got {first.blend_mode.value}"
        if "expect_mask_leaf_rgb" in c:
            elem = _find_with_parent(doc.layers, c["target_id"])[0]
            assert elem is not None and elem.mask is not None, f"{name}: mask missing"
            fill = elem.mask.subtree.fill
            r, g, b, _ = fill.color.to_rgba()
            got = [round(r * 255), round(g * 255), round(b * 255)]
            assert got == c["expect_mask_leaf_rgb"], f"{name}: rgb={got}"
        if c.get("expect_no_mask"):
            elem = _find_with_parent(doc.layers, c["target_id"])[0]
            assert elem is not None and elem.mask is None, f"{name}: expected no mask"
