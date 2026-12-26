"""Shared SVG <clipPath> import and saved <mask> round-trip tests (row 607 PR A)."""
import json
import os
import sys

REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(REPO_ROOT, "jas"))

from document.document import Document
from geometry.element import (
    Ellipse, Fill, FillRule, Group, Layer, Mask, Path, Rect, ReferenceElem, RgbColor, Transform,
)
from geometry.svg import document_to_svg, svg_to_document

FIXTURE_PATH = os.path.join(REPO_ROOT, "test_fixtures", "svg_clips", "clip_paths.json")


def _kind(elem) -> str:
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
    if isinstance(elem, ReferenceElem):
        return "reference"
    return type(elem).__name__.lower()


def _find_with_parent(nodes, target_id, parent=None):
    for n in nodes:
        if getattr(n, "id", None) == target_id:
            return n, parent
        children = getattr(n, "children", ())
        found = _find_with_parent(children, target_id, n)
        if found[0] is not None:
            return found
    return None, None


def _assert_white_opaque_fill_only(elem, label: str):
    assert getattr(elem, "id", None) is None, f"{label}: clip subtree element must have id=None, got {elem.id!r}"
    if isinstance(elem, Group):
        for c in elem.children:
            _assert_white_opaque_fill_only(c, label)
        return
    assert elem.fill is not None, f"{label}: clip leaf missing fill"
    r, g, b, a = elem.fill.color.to_rgba()
    assert (round(r * 255), round(g * 255), round(b * 255)) == (255, 255, 255), (
        f"{label}: clip leaf fill not white: {(r, g, b)}"
    )
    assert abs(elem.fill.opacity - 1.0) < 1e-6, f"{label}: clip leaf fill opacity != 1"
    assert elem.stroke is None, f"{label}: clip leaf must have stroke=None"
    assert abs(elem.opacity - 1.0) < 1e-6, f"{label}: clip leaf opacity != 1"


def test_svg_clip_paths_corpus():
    with open(FIXTURE_PATH, encoding="utf-8") as f:
        data = json.load(f)
    cases = data["clip_cases"]
    assert len(cases) >= 12

    for c in cases:
        name = c["name"]
        doc = svg_to_document(c["svg"])
        elem, parent = _find_with_parent(doc.layers, c["target_id"])
        assert elem is not None, f"{name}: target id={c['target_id']} not found"
        mask = getattr(elem, "mask", None)
        # No kind: nothing clips it.
        if c["expect_subtree_kind"] is None:
            assert mask is None, f"{name}: clipped"
            continue
        assert mask is not None, f"{name}: element mask missing"
        assert mask.clip is True and mask.invert is False and mask.disabled is False and mask.linked is True, (
            f"{name}: unexpected mask flags {mask}"
        )
        sub = mask.subtree
        assert _kind(sub) == c["expect_subtree_kind"], (
            f"{name}: subtree kind={_kind(sub)}, expected {c['expect_subtree_kind']}"
        )
        _assert_white_opaque_fill_only(sub, name)

        if "expect_subtree_transform" in c:
            tf = sub.transform
            assert tf is not None, f"{name}: subtree transform missing"
            got_tf = [tf.a, tf.b, tf.c, tf.d, tf.e, tf.f]
            for i, (g_v, w_v) in enumerate(zip(got_tf, c["expect_subtree_transform"])):
                assert abs(g_v - w_v) < 1e-3, f"{name}: tf[{i}]={g_v}, expected {w_v}"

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
            for i, (g_v, w_v) in enumerate(zip(got_itf, c["expect_inner_child_transform"])):
                assert abs(g_v - w_v) < 1e-3, f"{name}: inner_tf[{i}]={g_v}, expected {w_v}"

        if "expect_fill_rule" in c:
            target_leaf = sub.children[0] if isinstance(sub, Group) and len(sub.children) == 1 else sub
            assert isinstance(target_leaf, Path), f"{name}: expected Path for fill_rule check"
            want_fr = FillRule.EVENODD if c["expect_fill_rule"] == "evenodd" else FillRule.NONZERO
            assert target_leaf.fill_rule == want_fr, f"{name}: fill_rule={target_leaf.fill_rule}, expected {want_fr}"

        if isinstance(sub, Group):
            assert len(sub.children) == c["expect_child_count"], (
                f"{name}: group children={len(sub.children)}, expected {c['expect_child_count']}"
            )

        if c.get("expect_nested_mask"):
            assert getattr(sub, "mask", None) is not None, f"{name}: nested clipPath mask missing on subtree"

        if c.get("expect_wrapped_in_group_without_id"):
            assert isinstance(parent, Group), f"{name}: expected outer Group wrapper, got {type(parent)}"
            assert parent.id is None, f"{name}: outer Group wrapper must have id=None, got {parent.id}"
            assert parent.mask is not None, f"{name}: outer Group missing mask"
            assert _kind(parent.mask.subtree) == c["expect_outer_mask_kind"], (
                f"{name}: outer mask kind={_kind(parent.mask.subtree)}"
            )


def test_svg_saved_masks_roundtrip():
    enabled_mask = Mask(
        subtree=Rect(x=15.0, y=15.0, width=45.0, height=45.0, fill=Fill(RgbColor(1.0, 1.0, 1.0))),
        clip=True, invert=False, disabled=False, linked=True, unlink_transform=None,
    )
    disabled_mask = Mask(
        subtree=Ellipse(cx=45.0, cy=45.0, rx=20.0, ry=20.0, fill=Fill(RgbColor(0.5, 0.5, 0.5))),
        clip=False, invert=True, disabled=True, linked=False,
        unlink_transform=Transform(a=1.0, b=0.0, c=0.0, d=1.0, e=7.5, f=15.0),
    )
    doc = Document(layers=(Layer(children=(
        Rect(x=0.0, y=0.0, width=90.0, height=90.0, fill=Fill(RgbColor(1.0, 0.0, 0.0)), id="r1", mask=enabled_mask),
        Rect(x=0.0, y=0.0, width=90.0, height=90.0, fill=Fill(RgbColor(0.0, 0.0, 1.0)), id="r2", mask=disabled_mask),
    )),))
    svg = document_to_svg(doc)
    assert '<mask id="jas-m1"' in svg, f"missing <mask> def in SVG:\n{svg}"
    assert 'mask="url(#jas-m1)"' in svg, f"missing standard mask= on enabled element:\n{svg}"
    assert 'jas:mask="url(#jas-m2)"' in svg, f"missing jas:mask= on disabled element:\n{svg}"
    assert 'mask="url(#jas-m2)"' not in svg.replace('jas:mask="url(#jas-m2)"', ""), (
        f"disabled mask must not emit standard mask= attribute:\n{svg}"
    )
    reopened = svg_to_document(svg)
    r1, _ = _find_with_parent(reopened.layers, "r1")
    r2, _ = _find_with_parent(reopened.layers, "r2")
    assert r1 is not None and r1.mask is not None
    assert r1.mask.clip is True and r1.mask.invert is False and r1.mask.disabled is False and r1.mask.linked is True
    assert isinstance(r1.mask.subtree, Rect)
    assert r2 is not None and r2.mask is not None
    assert r2.mask.clip is False and r2.mask.invert is True and r2.mask.disabled is True and r2.mask.linked is False
    assert r2.mask.unlink_transform is not None
    assert abs(r2.mask.unlink_transform.e - 7.5) < 1e-3 and abs(r2.mask.unlink_transform.f - 15.0) < 1e-3
    assert isinstance(r2.mask.subtree, Ellipse)

    # Old jas files without masks open unchanged and re-save with no <mask>.
    legacy = (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"'
        ' viewBox="0 0 100 100" width="100" height="100">\n'
        '  <g inkscape:groupmode="layer" inkscape:label="Layer 1">\n'
        '    <rect x="10" y="10" width="40" height="40" fill="rgb(255,0,0)" stroke="none" id="old_r"/>\n'
        '  </g>\n'
        '</svg>'
    )
    legacy_doc = svg_to_document(legacy)
    old_r, _ = _find_with_parent(legacy_doc.layers, "old_r")
    assert old_r is not None and old_r.mask is None
    legacy_out = document_to_svg(legacy_doc)
    assert "<mask" not in legacy_out and "mask=" not in legacy_out


def test_nested_svg_viewport_clip_details():
    vis = svg_to_document(
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200" width="200" height="200">'
        '<svg id="t" x="40" y="40" width="80" height="80" overflow="visible">'
        '<rect x="-20" y="-20" width="160" height="160" fill="#e00"/></svg></svg>'
    )
    t, _ = _find_with_parent(vis.layers, "t")
    assert t is not None and getattr(t, "mask", None) is None

    meet = svg_to_document(
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200" width="200" height="200">'
        '<svg id="t" x="20" y="40" width="160" height="80" viewBox="0 0 40 40">'
        '<rect x="-30" y="0" width="100" height="40" fill="#e00"/></svg></svg>'
    )
    t, _ = _find_with_parent(meet.layers, "t")
    assert t is not None and t.mask is not None and isinstance(t.mask.subtree, Rect)
    r = t.mask.subtree
    assert abs(r.x - (-15.0)) < 1e-3 and abs(r.y) < 1e-3 and abs(r.width - 60.0) < 1e-3 and abs(r.height - 30.0) < 1e-3

    zero = svg_to_document(
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200" width="200" height="200">'
        '<svg id="t" x="40" y="40" width="0" height="80">'
        '<rect width="80" height="80" fill="#e00"/></svg></svg>'
    )
    t, _ = _find_with_parent(zero.layers, "t")
    assert t is not None and t.mask is not None and isinstance(t.mask.subtree, Group)
    assert len(t.mask.subtree.children) == 0


def test_group_title_preserves_whitespace():
    doc = svg_to_document(
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100">'
        '<g id="g"><title>  spaced title  </title><rect x="10" y="10" width="20" height="20" fill="#000"/></g>'
        '</svg>'
    )
    g, _ = _find_with_parent(doc.layers, "g")
    assert g is not None and g.name == "  spaced title  "


def test_clip_obb_counts_visibility_hidden_text():
    doc = svg_to_document(
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 240 160" width="240" height="160">'
        '<defs><clipPath id="c" clipPathUnits="objectBoundingBox">'
        '<rect x="0.1" y="0.1" width="0.8" height="0.8"/></clipPath></defs>'
        '<g id="t" clip-path="url(#c)">'
        '<rect x="60" y="50" width="60" height="40" fill="#2060c0"/>'
        '<text x="10" y="30" font-size="16" visibility="hidden">Hi</text>'
        '</g></svg>'
    )
    t, _ = _find_with_parent(doc.layers, "t")
    assert t is not None and t.mask is not None and t.mask.subtree.transform is not None
    tf = t.mask.subtree.transform
    # Rect alone has OBB x=45..90 pt (e=45, a=45). Hidden text at x=7.5 pt widens the box left.
    assert tf.e < 40.0 and tf.a > 50.0, f"expected hidden text to widen group OBB, got {tf}"


def test_mask_dangling_use_reference_does_not_crash():
    doc = svg_to_document(
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 240 160" width="240" height="160">'
        '<defs><mask id="m"><rect x="0" y="0" width="240" height="160" fill="#fff"/></mask></defs>'
        '<use id="t" href="#missing" x="10" y="5" mask="url(#m)"/>'
        '</svg>'
    )
    t, _ = _find_with_parent(doc.layers, "t")
    assert t is not None and t.mask is not None
    crop = getattr(t.mask.subtree, "mask", None)
    assert crop is not None and isinstance(crop.subtree, Rect)
    assert crop.subtree.width == 0.0 and crop.subtree.height == 0.0


def test_saved_mask_transformed_subtree_bounds_not_corrupted():
    import xml.etree.ElementTree as ET
    m = Mask(
        subtree=Rect(
            x=100.0, y=100.0, width=20.0, height=10.0,
            fill=Fill(RgbColor(1.0, 1.0, 1.0)),
            transform=Transform(a=1.0, b=0.0, c=0.0, d=1.0, e=50.0, f=40.0),
        ),
        clip=True, invert=False, disabled=False, linked=True, unlink_transform=None,
    )
    doc = Document(layers=(Layer(children=(
        Rect(x=150.0, y=140.0, width=20.0, height=10.0, fill=Fill(RgbColor(1.0, 0.0, 0.0)), id="r1", mask=m),
    )),))
    svg = document_to_svg(doc)
    root = ET.fromstring(svg)
    masks = [n for n in root.iter() if n.tag.endswith("}mask") or n.tag == "mask"]
    assert len(masks) == 1
    mx = float(masks[0].get("x"))
    my = float(masks[0].get("y"))
    mw = float(masks[0].get("width"))
    mh = float(masks[0].get("height"))
    # Subtree sits at (150..170, 140..150) pt -> (200..226.67, 186.67..200) px.
    assert mx >= 195.0 and mx <= 200.5 and mw >= 26.0 and mw <= 35.0, (
        f"saved mask region {(mx, my, mw, mh)} corrupted by AABB helper shadowing"
    )
    assert my >= 180.0 and my <= 187.0 and mh >= 13.0 and mh <= 20.0, (
        f"saved mask region {(mx, my, mw, mh)} corrupted by AABB helper shadowing"
    )
