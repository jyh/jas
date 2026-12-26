"""Shared parity corpus (``test_fixtures/algorithms/mask_normalize_and_ids.json``)
for Item 266 (F-246-08 + Item 261 (5)): ``normalize_document``,
``dedupe_element_ids``, ``clear_ids``, ``element_ids``, and paste
``_settle_names`` descend into ``Mask.subtree`` (as well as
``TransformedElem.child`` and ``CompoundShape.operands``).

Twin runners:
- Rust: ``jas_dioxus/src/geometry/normalize.rs::mask_normalize_and_ids_corpus``
- Swift: ``JasSwift/Tests/Geometry/SvgTests.swift::maskNormalizeAndIdsCorpus``
"""

from __future__ import annotations

import dataclasses
import json
import os
import sys

_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
_JAS = os.path.join(_ROOT, "jas")
if _JAS not in sys.path:
    sys.path.insert(0, _JAS)

from document.controller import Controller, element_ids
from document.document import Document, ElementSelection, Selection
from document.model import Model
from document.op_apply import apply_paste
from geometry.element import (
    Color,
    CompoundOperation,
    CompoundShape,
    Fill,
    Group,
    Layer,
    Rect,
    RgbColor,
    Transform,
    TransformedElem,
    clear_ids,
)
from geometry.normalize import normalize_document
from geometry.svg import document_to_svg, svg_to_document

_FIXTURE = os.path.join(
    _ROOT, "test_fixtures", "algorithms", "mask_normalize_and_ids.json"
)


def _walk_all_with_masks(elem):
    yield elem
    for c in getattr(elem, "children", None) or ():
        yield from _walk_all_with_masks(c)
    for o in getattr(elem, "operands", None) or ():
        yield from _walk_all_with_masks(o)
    if getattr(elem, "child", None) is not None:
        yield from _walk_all_with_masks(elem.child)
    if getattr(elem, "mask", None) is not None:
        yield from _walk_all_with_masks(elem.mask.subtree)


def test_mask_normalize_and_ids_corpus():
    with open(_FIXTURE, encoding="utf-8") as f:
        data = json.load(f)

    # 1. normalize_document normalizes rgba inside Mask.subtree
    doc = svg_to_document(data["normalize_mask_svg"])
    host = doc.layers[0].children[0]
    assert host.mask is not None
    mask_rects = [e for e in _walk_all_with_masks(host.mask.subtree) if isinstance(e, Rect)]
    assert len(mask_rects) == 1
    mr = mask_rects[0]
    assert mr.fill is not None
    assert abs(mr.fill.color.alpha - 1.0) < 1e-6, f"mask fill color alpha={mr.fill.color.alpha}"
    assert abs(mr.fill.opacity - 0.5) < 1e-6, f"mask fill opacity={mr.fill.opacity}"
    assert mr.stroke is not None
    assert abs(mr.stroke.color.alpha - 1.0) < 1e-6, f"mask stroke color alpha={mr.stroke.color.alpha}"
    assert abs(mr.stroke.opacity - 0.25) < 1e-6, f"mask stroke opacity={mr.stroke.opacity}"

    # Also TransformedElem.child and CompoundShape.operands in normalize_document
    raw_rect = Rect(x=0, y=0, width=10, height=10, fill=Fill(color=RgbColor(1.0, 0.0, 0.0, 0.5), opacity=1.0))
    wrapped = TransformedElem(child=raw_rect, transform=Transform.scale(2.0, 2.0), scale_strokes=False)
    comp = CompoundShape(operation=CompoundOperation.UNION, operands=(raw_rect,))
    norm_doc = normalize_document(Document(layers=(Layer(name="L", children=(wrapped, comp)),)))
    w_child = norm_doc.layers[0].children[0].child
    c_op = norm_doc.layers[0].children[1].operands[0]
    assert abs(w_child.fill.color.alpha - 1.0) < 1e-6 and abs(w_child.fill.opacity - 0.5) < 1e-6
    assert abs(c_op.fill.color.alpha - 1.0) < 1e-6 and abs(c_op.fill.opacity - 0.5) < 1e-6

    # 2a. dedupe_element_ids: canvas element first, mask duplicate cleared
    d2a = svg_to_document(data["dedupe_canvas_then_mask_svg"])
    first_r, host_r = d2a.layers[0].children[0], d2a.layers[0].children[1]
    assert first_r.id == "dup"
    assert host_r.mask is not None
    mask_ids = [e.id for e in _walk_all_with_masks(host_r.mask.subtree) if e.id is not None]
    assert "dup" not in mask_ids, f"duplicate id survived in mask: {mask_ids}"
    assert "mg" in mask_ids

    # 2b. dedupe_element_ids: mask first, later canvas duplicate cleared
    d2b = svg_to_document(data["dedupe_mask_then_canvas_svg"])
    host_first, later_r = d2b.layers[0].children[0], d2b.layers[0].children[1]
    assert host_first.mask is not None
    mask_ids_b = [e.id for e in _walk_all_with_masks(host_first.mask.subtree) if e.id is not None]
    assert "dup" in mask_ids_b
    assert later_r.id is None, f"later canvas duplicate survived: {later_r.id}"

    # 2c. dedupe_element_ids: host and its own mask share id -> host keeps it, mask cleared
    d2c = svg_to_document(data["dedupe_host_and_own_mask_svg"])
    host_c = d2c.layers[0].children[0]
    assert host_c.id == "same"
    assert host_c.mask is not None
    mask_ids_c = [e.id for e in _walk_all_with_masks(host_c.mask.subtree) if e.id is not None]
    assert "same" not in mask_ids_c, f"own-mask duplicate survived: {mask_ids_c}"

    # 3. clear_ids / copy_selection clears ids inside mask subtree
    d3 = svg_to_document(data["copy_and_paste_masked_svg"])
    assert {"mhost", "mg1", "mr1"} <= element_ids(d3)
    cleared = clear_ids(d3.layers[0].children[0])
    cleared_ids = [e.id for e in _walk_all_with_masks(cleared) if e.id is not None]
    assert cleared_ids == [], f"clear_ids left mask ids: {cleared_ids}"

    m3 = Model(document=dataclasses.replace(d3, selection=Selection([ElementSelection.all((0, 0))])))
    Controller(m3).copy_selection(10.0, 0.0)
    copied = m3.document.layers[0].children[1]
    copied_ids = [e.id for e in _walk_all_with_masks(copied) if e.id is not None]
    assert copied_ids == [], f"copy_selection left mask ids: {copied_ids}"

    # 4. paste renames mask ids so no duplicate XML ids exist in document
    m4 = Model(document=d3)
    pasted_svg = document_to_svg(d3)
    assert apply_paste(m4, pasted_svg, 20.0, False)
    all_ids = [
        e.id
        for layer in m4.document.layers
        for e in _walk_all_with_masks(layer)
        if getattr(e, "id", None) is not None
    ]
    assert len(all_ids) == len(set(all_ids)), f"paste produced duplicate ids: {all_ids}"
    assert {"mhost", "mg1", "mr1", "mhost-2", "mg1-2", "mr1-2"} <= set(all_ids), f"got {all_ids}"

    # 5. Order 345(g): dependency_index walks Mask.subtree for edges only
    # (mask-internal ids stay out of targetable, matching the render resolver),
    # while live copies inside a mask targeting a canvas element register rdeps
    # and trigger orphaned_references when the canvas target is deleted.
    from document.dependency_index import dependency_index, orphaned_references
    from geometry.live import resolver_from_document

    d5_mask_target = svg_to_document(data["mask_live_copy_svg"])
    assert resolver_from_document(d5_mask_target).resolve("a") is None
    idx5_mask = dependency_index(d5_mask_target)
    assert idx5_mask.deps == {"c": ["a"]}, f"mask_live_copy_svg deps={idx5_mask.deps}"
    assert idx5_mask.rdeps == {}, f"mask-internal id 'a' must not be targetable: {idx5_mask.rdeps}"
    assert idx5_mask.dangling == ["c"], f"expected dangling=['c'], got {idx5_mask.dangling}"

    d5_canvas_ref = svg_to_document(data["canvas_ref_to_mask_id_svg"])
    assert resolver_from_document(d5_canvas_ref).resolve("a") is None
    idx5_canvas = dependency_index(d5_canvas_ref)
    assert idx5_canvas.rdeps == {}, f"mask-internal id 'a' must not be targetable: {idx5_canvas.rdeps}"
    assert idx5_canvas.dangling == ["u"], f"expected dangling=['u'], got {idx5_canvas.dangling}"

    d5 = svg_to_document(data["mask_live_copy_of_canvas_svg"])
    idx5 = dependency_index(d5)
    assert idx5.dangling == [], f"canvas target 'a' should resolve: {idx5.dangling}"
    assert idx5.rdeps == {"a": ["c"]}, f"mask live copy edge missing: {idx5.rdeps}"
    assert orphaned_references(d5, [[0, 0]]) == ["c"]
    assert orphaned_references(d5, [[0, 0], [0, 1]]) == []
    m5 = Model(document=dataclasses.replace(d5, selection=Selection([ElementSelection.all((0, 1))])))
    Controller(m5).copy_selection(0.0, 50.0)
    assert orphaned_references(m5.document, [[0, 0]]) == ["/0/2/mask/1", "c"]
    assert orphaned_references(m5.document, [[0, 0], [0, 1]]) == ["/0/2/mask/1"]
    assert orphaned_references(m5.document, [[0, 0], [0, 1], [0, 2]]) == []

    # 6. Order 345(a): pasting a shape (or group member) whose mask holds a live
    # copy brings its symbol master into an empty target, and renames both master
    # and mask live copy when the target already holds a different symbol of that id.
    from geometry.element import ReferenceElem

    for key in ("paste_mask_ref_shape_svg", "paste_mask_ref_group_member_svg"):
        payload = data[key]
        # (i) empty target
        m_empty = Model(document=Document(layers=(Layer(name="L", children=()),)))
        assert apply_paste(m_empty, payload, 24.0, False), f"{key} empty paste failed"
        sym_ids = [s.id for s in m_empty.document.symbols]
        assert sym_ids == ["msym"], f"{key} empty symbols={sym_ids}"
        pasted_elem = m_empty.document.layers[0].children[-1]
        refs = [e for e in _walk_all_with_masks(pasted_elem) if isinstance(e, ReferenceElem)]
        assert [r.target for r in refs] == ["msym"], f"{key} empty refs={refs}"

        # (ii) target holding another symbol with id="msym"
        m_conf = Model(document=svg_to_document(data["paste_mask_ref_conflict_target_svg"]))
        assert apply_paste(m_conf, payload, 24.0, False), f"{key} conflict paste failed"
        sym_ids_c = [s.id for s in m_conf.document.symbols]
        assert sym_ids_c == ["msym", "msym-2"], f"{key} conflict symbols={sym_ids_c}"
        pasted_elem_c = m_conf.document.layers[0].children[-1]
        refs_c = [e for e in _walk_all_with_masks(pasted_elem_c) if isinstance(e, ReferenceElem)]
        assert [r.target for r in refs_c] == ["msym-2"], f"{key} conflict refs={refs_c}"

    # Control: plain shape with unused symbol in payload brings no symbol.
    m_plain = Model(document=Document(layers=(Layer(name="L", children=()),)))
    assert apply_paste(m_plain, data["paste_plain_shape_with_unused_sym_svg"], 24.0, False)
    assert [s.id for s in m_plain.document.symbols] == []

    # 7. Order 345(c) & (i): Scale Strokes OFF live copy whose original wears a
    # mask with an id parses its non-identity matrix and clears mask ids on the
    # drawn stand-in so the saved SVG holds that id once.
    d7 = svg_to_document(data["scale_strokes_off_ref_masked_svg"])
    w7 = d7.layers[0].children[1]
    assert isinstance(w7, TransformedElem), f"expected TransformedElem, got {type(w7)}"
    assert abs(w7.matrix.a - 2.0) < 1e-6 and abs(w7.matrix.d - 2.0) < 1e-6, (
        f"expected non-identity scale matrix, got {w7.matrix}"
    )
    saved7 = document_to_svg(d7)
    assert saved7.count('id="mid"') == 1, f"expected id='mid' once in saved SVG:\n{saved7}"

    # 8. Order 345(h) & (j): _settle_names brings a symbol whose mask holds the
    # referenced id into both an empty target and a target holding a DIFFERENT
    # element of that id inside a mask (is_the_documents walks masks).
    m_sym_empty = Model(document=Document(layers=(Layer(name="L", children=()),)))
    assert apply_paste(m_sym_empty, data["paste_ref_to_symbol_mask_id_svg"], 10.0, False)
    assert [s.id for s in m_sym_empty.document.symbols] == ["sym_host"]

    m_sym_conf = Model(document=svg_to_document(data["paste_ref_to_symbol_mask_id_conflict_target_svg"]))
    assert apply_paste(m_sym_conf, data["paste_ref_to_symbol_mask_id_svg"], 10.0, False)
    assert [s.id for s in m_sym_conf.document.symbols] == ["sym_host"], (
        f"conflict target dropped sym_host: {[s.id for s in m_sym_conf.document.symbols]}"
    )
    sym_mask_ids = [
        e.id for e in _walk_all_with_masks(m_sym_conf.document.symbols[0].mask.subtree)
        if getattr(e, "id", None) is not None
    ]
    assert sym_mask_ids == ["inner_mid-2"], f"expected renamed mask id, got {sym_mask_ids}"
    pasted_u = m_sym_conf.document.layers[0].children[-1]
    assert isinstance(pasted_u, ReferenceElem) and pasted_u.target == "inner_mid-2"

    # 9. Order 345(j): _settle_names `held` walks masks on drawing.layers so an
    # id already held inside a layer element's mask does not pull a duplicate
    # symbol from drawing.symbols.
    from document.op_apply import _settle_names
    from geometry.element import Mask

    held_drawing = Document(
        layers=(
            Layer(
                name="L",
                children=(
                    Rect(
                        x=0.0, y=0.0, width=20.0, height=20.0, id="holder",
                        mask=Mask(subtree=Rect(x=0.0, y=0.0, width=10.0, height=10.0, id="mheld")),
                    ),
                    ReferenceElem(target="mheld", id="u_held"),
                ),
            ),
        ),
        symbols=(Rect(x=0.0, y=0.0, width=10.0, height=10.0, id="mheld"),),
    )
    _, brought_held = _settle_names(Document(layers=(Layer(name="L", children=()),)), held_drawing)
    assert brought_held == (), f"held mask id pulled symbol: {brought_held}"

    # 10. Order 345(j): pasting a Layer whose id is named from inside a mask
    # with preserve_layers=False wraps the layer as a Group keeping that id.
    m_lyr = Model(document=Document(layers=(Layer(name="L", children=()),)))
    assert apply_paste(m_lyr, data["paste_layer_named_from_mask_svg"], 10.0, False)
    lyr_groups = [
        c for c in m_lyr.document.layers[0].children
        if isinstance(c, Group) and not isinstance(c, Layer) and c.id == "lyr_target"
    ]
    assert len(lyr_groups) == 1, f"expected Group id='lyr_target', got {m_lyr.document.layers[0].children}"

    # 11. Order 350: pasting a symbol that holds a dangling live copy (directly
    # or inside its mask) into another page holding the same symbol reuses it
    # instead of doubling it to msym-2.
    for key in (
        "paste_symbol_with_dangling_ref_svg",
        "paste_symbol_whose_mask_has_dangling_ref_svg",
    ):
        payload = data[key]
        m_dang = Model(document=svg_to_document(payload))
        assert apply_paste(m_dang, payload, 24.0, False), f"{key} paste failed"
        sym_ids_d = [s.id for s in m_dang.document.symbols]
        assert sym_ids_d == ["msym"], f"{key} doubled symbol: {sym_ids_d}"
        pasted_d = m_dang.document.layers[0].children[-1]
        assert isinstance(pasted_d, ReferenceElem) and pasted_d.target == "msym", (
            f"{key} pasted copy target: {pasted_d}"
        )
