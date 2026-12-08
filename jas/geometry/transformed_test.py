"""Tests for ``TransformedElem``, ``geometry.transformed``, SVG/test-JSON
round-trips, and ``Controller.release_transform`` (G53).

Arms (a) through (n), mirroring Rust's transformed wrapper and release tests:
(a) Axis-aligned scale OFF keeps Rect and scales radii per axis.
(b) Rotated rect OFF becomes a 10-command Path starting at rotate(30)(2, 1).
(c) Scale Strokes ON preserves geometry and composes matrix outside child transform.
(d) Wrapper own transform composes on top and opacity multiplies in.
(e) Child's own transform scales stroke by sqrt(|det|) under OFF.
(f) Negative scale OFF normalizes rect origin to min corner with positive width.
(g) Non-uniform scale OFF on Ellipse rotates axes when major/minor swap.
(h) Mirrored ArcTo OFF flips sweep, maps endpoint, and preserves radii.
(i) Nested OFF-in-OFF composes to one wrapper; ON-in-OFF scales stroke.
(j) Controller.release_transform replaces in place, preserves selection, undoes; no-op leaves no undo.
(k) Controller.release_transform enters selected Groups.
(l) SVG round-trip with and without own transform, plus hand-written transform-only group.
(m) Test JSON round-trip of nested wrappers and strict refusal when scale_strokes is missing.
(n) TransformedElem.bounds boxes the child's bounds through matrix.
"""

from __future__ import annotations

import json

import pytest

from document.controller import Controller
from document.document import Document, ElementSelection, Selection
from document.model import Model
from geometry.element import (
    ArcTo,
    Color,
    Ellipse,
    Fill,
    Group,
    Layer,
    MoveTo,
    Path,
    Rect,
    Stroke,
    Transform,
    TransformedElem,
)
from geometry.svg import document_to_svg, svg_to_document
from geometry.test_json import _element_json, parse_element_json


def _r(*, rx: float = 1.0, ry: float = 0.5, opacity: float = 1.0,
       transform: Transform | None = None) -> Rect:
    return Rect(
        x=1.0, y=1.0, width=4.0, height=2.0, rx=rx, ry=ry,
        stroke=Stroke(color=Color.BLACK, width=1.0),
        opacity=opacity, transform=transform, id="child",
    )


def test_a_axis_aligned_scale_off_keeps_rect():
    w = TransformedElem(
        child=_r(), matrix=Transform.scale(2.0, 3.0), scale_strokes=False,
        id="wrapper",
    )
    out = w.released()
    assert isinstance(out, Rect)
    assert (out.x, out.y, out.width, out.height, out.rx, out.ry) == (
        2.0, 3.0, 8.0, 6.0, 2.0, 1.5,
    )
    assert out.stroke is not None and out.stroke.width == 1.0
    assert out.transform is None
    assert out.id == "child"


def test_b_rotated_rect_off_becomes_path():
    rot = Transform.rotate(30.0)
    w = TransformedElem(child=_r(), matrix=rot, scale_strokes=False)
    out = w.released()
    assert isinstance(out, Path)
    assert len(out.d) == 10
    assert isinstance(out.d[0], MoveTo)
    ex, ey = rot.apply_point(2.0, 1.0)
    assert out.d[0].x == pytest.approx(ex)
    assert out.d[0].y == pytest.approx(ey)
    assert out.id == "child"


def test_c_scale_strokes_on_composes_outside_child_transform():
    w = TransformedElem(
        child=_r(), matrix=Transform.scale(2.0, 3.0), scale_strokes=True,
    )
    out = w.released()
    assert isinstance(out, Rect)
    assert (out.x, out.width) == (1.0, 4.0)
    assert out.transform == Transform.scale(2.0, 3.0)

    r_tx = _r(transform=Transform.translate(5.0, 0.0))
    w2 = TransformedElem(
        child=r_tx, matrix=Transform.scale(2.0, 1.0), scale_strokes=True,
    )
    out2 = w2.released()
    assert isinstance(out2, Rect)
    assert out2.transform == Transform(a=2.0, b=0.0, c=0.0, d=1.0, e=10.0, f=0.0)


def test_d_wrapper_own_transform_and_opacity():
    w = TransformedElem(
        child=_r(opacity=0.8),
        matrix=Transform.scale(2.0, 3.0),
        scale_strokes=False,
        transform=Transform.translate(5.0, 7.0),
        opacity=0.5,
    )
    out = w.released()
    assert out.transform == Transform.translate(5.0, 7.0)
    assert out.opacity == pytest.approx(0.4)


def test_e_child_own_transform_scales_stroke_under_off():
    r = _r(rx=0.0, ry=0.0, transform=Transform.scale(2.0, 2.0))
    w = TransformedElem(child=r, matrix=Transform(), scale_strokes=False)
    out = w.released()
    assert isinstance(out, Rect)
    assert (out.x, out.width) == (2.0, 8.0)
    assert out.stroke is not None and out.stroke.width == 2.0
    assert out.transform is None


def test_f_negative_scale_off_normalizes_rect_origin():
    r = _r(rx=0.0, ry=0.0)
    w = TransformedElem(
        child=r, matrix=Transform.scale(-1.0, 1.0), scale_strokes=False,
    )
    out = w.released()
    assert isinstance(out, Rect)
    assert (out.x, out.width) == (-5.0, 4.0)


def test_g_ellipse_scale_off_rotates_when_axes_swap():
    el = Ellipse(cx=0.0, cy=0.0, rx=2.0, ry=1.0)
    w = TransformedElem(
        child=el, matrix=Transform.scale(1.0, 3.0), scale_strokes=False,
    )
    out = w.released()
    assert isinstance(out, Ellipse)
    assert out.rx == pytest.approx(3.0)
    assert out.ry == pytest.approx(2.0)
    assert out.transform is not None
    assert abs(out.transform.a - 0.0) < 1e-12
    assert abs(out.transform.b - 1.0) < 1e-12


def test_h_mirrored_arc_flips_sweep_and_keeps_radii():
    p = Path(d=(
        MoveTo(0.0, 0.0),
        ArcTo(rx=2.0, ry=1.0, x_rotation=0.0, large_arc=False, sweep=True,
              x=4.0, y=0.0),
    ))
    w = TransformedElem(
        child=p, matrix=Transform.scale(-1.0, 1.0), scale_strokes=False,
    )
    out = w.released()
    assert isinstance(out, Path)
    arc = out.d[1]
    assert isinstance(arc, ArcTo)
    assert arc.sweep is False
    assert arc.x == pytest.approx(-4.0)
    assert arc.rx == pytest.approx(2.0)
    assert arc.ry == pytest.approx(1.0)


def test_i_nested_wrappers_off_in_off_and_on_in_off():
    inner_off = TransformedElem(
        child=_r(), matrix=Transform.scale(2.0, 1.0), scale_strokes=False,
    )
    outer_off = TransformedElem(
        child=inner_off, matrix=Transform.scale(1.0, 3.0), scale_strokes=False,
    )
    out_off = outer_off.released()
    assert isinstance(out_off, TransformedElem)
    assert out_off.matrix == Transform.scale(2.0, 3.0)
    assert out_off.scale_strokes is False
    assert out_off.child == _r()

    inner_on = TransformedElem(
        child=_r(rx=0.0, ry=0.0),
        matrix=Transform.scale(4.0, 4.0),
        scale_strokes=True,
    )
    outer_id = TransformedElem(
        child=inner_on, matrix=Transform(), scale_strokes=False,
    )
    out_on = outer_id.released()
    assert isinstance(out_on, Rect)
    assert out_on.width == pytest.approx(16.0)
    assert out_on.stroke is not None and out_on.stroke.width == pytest.approx(4.0)


def test_j_controller_release_transform_in_place_undo_and_noop():
    child = Rect(x=2.0, y=2.0, width=10.0, height=10.0, id="child")
    wrapper = TransformedElem(
        child=child, matrix=Transform.scale(2.0, 3.0), scale_strokes=False,
    )
    doc = Document(
        layers=(Layer(name="Layer 1", children=(wrapper,)),),
        selection=Selection((ElementSelection.all((0, 0)),)),
    )
    model = Model(document=doc)
    before_layers = model.document.layers

    Controller(model).release_transform()
    released = model.document.get_element((0, 0))
    assert isinstance(released, Rect)
    assert (released.x, released.y, released.width, released.height) == (
        4.0, 6.0, 20.0, 30.0,
    )
    assert released.id == "child"
    assert len(model.document.layers[0].children) == 1
    assert model.document.selection == Selection((ElementSelection.all((0, 0)),))

    model.undo()
    assert model.document.layers == before_layers

    plain_doc = Document(
        layers=(Layer(name="Layer 1", children=(child,)),),
        selection=Selection((ElementSelection.all((0, 0)),)),
    )
    plain_model = Model(document=plain_doc)
    plain_layers = plain_model.document.layers
    Controller(plain_model).release_transform()
    assert plain_model.document.layers == plain_layers
    assert not plain_model.can_undo


def test_k_controller_release_transform_enters_selected_group():
    child = Rect(x=2.0, y=2.0, width=10.0, height=10.0, id="child")
    wrapper = TransformedElem(
        child=child, matrix=Transform.scale(2.0, 3.0), scale_strokes=False,
    )
    grp = Group(children=(wrapper,))
    doc = Document(
        layers=(Layer(name="Layer 1", children=(grp,)),),
        selection=Selection((ElementSelection.all((0, 0)),)),
    )
    model = Model(document=doc)
    Controller(model).release_transform()
    released = model.document.get_element((0, 0, 0))
    assert isinstance(released, Rect)
    assert (released.x, released.y, released.width, released.height) == (
        4.0, 6.0, 20.0, 30.0,
    )


def test_l_svg_round_trip_and_handwritten_transform_only():
    child = Rect(
        x=3.0, y=3.0, width=12.0, height=12.0,
        stroke=Stroke(color=Color.BLACK, width=3.0),
        id="c",
    )
    for own, scale_strokes in (
        (Transform.translate(6.0, 9.0), False),
        (None, True),
    ):
        w = TransformedElem(
            child=child, matrix=Transform.scale(2.0, 3.0),
            scale_strokes=scale_strokes, transform=own, id="w",
        )
        doc = Document(layers=(Layer(name="Layer 1", children=(w,)),))
        svg = document_to_svg(doc)
        back = svg_to_document(svg)
        assert back.layers == doc.layers

    handwritten = (
        '<svg xmlns="http://www.w3.org/2000/svg"'
        ' xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape">\n'
        '  <g inkscape:groupmode="layer" inkscape:label="L">\n'
        '    <g data-jas-live="transformed" data-jas-scale-strokes="false"'
        ' transform="matrix(2,0,0,3,0,0)">\n'
        '      <rect x="4" y="4" width="16" height="16"/>\n'
        '    </g>\n'
        '  </g>\n'
        '</svg>'
    )
    parsed = svg_to_document(handwritten)
    elem = parsed.get_element((0, 0))
    assert isinstance(elem, TransformedElem)
    assert elem.matrix == Transform.scale(2.0, 3.0)
    assert elem.transform is None
    assert elem.scale_strokes is False
    assert isinstance(elem.child, Rect)
    assert (elem.child.x, elem.child.width) == (3.0, 12.0)


def test_m_test_json_round_trip_and_strict_refusal():
    rect = Rect(
        x=1.0, y=2.0, width=10.0, height=5.0,
        fill=Fill(color=Color.BLACK),
        stroke=Stroke(color=Color.BLACK, width=1.5),
        transform=Transform.rotate(30.0),
    )
    for scale_strokes in (False, True):
        inner = TransformedElem(
            child=rect, matrix=Transform.scale(2.0, 3.0),
            scale_strokes=scale_strokes,
        )
        outer = TransformedElem(
            child=inner, matrix=Transform.shear(0.25, 0.0),
            scale_strokes=not scale_strokes,
        )
        encoded = _element_json(outer)
        assert '"kind":"transformed"' in encoded
        back = parse_element_json(json.loads(encoded))
        assert _element_json(back) == encoded
        assert isinstance(back, TransformedElem)
        assert back.scale_strokes is (not scale_strokes)
        assert isinstance(back.child, TransformedElem)
        assert back.child.scale_strokes is scale_strokes
        assert back.child.matrix == Transform.scale(2.0, 3.0)

    bad = {
        "type": "live",
        "kind": "transformed",
        "opacity": 1.0,
        "transform": None,
        "locked": False,
        "visibility": "preview",
        "matrix": {"a": 1.0, "b": 0.0, "c": 0.0, "d": 1.0, "e": 0.0, "f": 0.0},
        "child": {
            "type": "group",
            "children": [],
            "opacity": 1.0,
            "transform": None,
            "locked": False,
            "visibility": "preview",
        },
    }
    with pytest.raises(ValueError, match="no scale_strokes"):
        parse_element_json(bad)


def test_n_bounds_boxes_child_through_matrix():
    w = TransformedElem(
        child=Rect(x=1.0, y=1.0, width=2.0, height=2.0),
        matrix=Transform.scale(2.0, 3.0),
    )
    assert w.bounds() == (2.0, 3.0, 4.0, 6.0)
