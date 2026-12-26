"""Tests for ``TransformedElem``, ``geometry.transformed``, SVG/test-JSON
round-trips, and ``Controller.release_transform`` (G53).

Arms (a) through (w), mirroring Rust's transformed wrapper and release tests:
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
(o) Path maps MoveTo, LineTo, CurveTo, QuadTo, SmoothCurveTo, SmoothQuadTo and ClosePath.
(p) Line, Polyline, Polygon and Group map geometry and scale Line stroke under OFF.
(q) Sheared Rect becomes Path keeping fill, opacity, mask, name, id and scaled dashed stroke.
(r) Axis-aligned Ellipse under scale OFF omits zero rotation and scales stroke.
(s) Mirrored Rect under scale(-2, 3) keeps positive corner radii via abs.
(t) Unmapped Text keeps the wrapper matrix composed outside its own transform.
(u) SVG writes transform as W*M, round-trips opacity/lock/name, and rejects multi-child wrapper.
(v) Test JSON preserves wrapper common fields and refuses a wrapper missing matrix.
(w) Quarter-turn ArcTo updates x_rotation to 90 degrees exactly.
"""

from __future__ import annotations

import dataclasses
import json

import pytest

from document.controller import Controller
from document.document import Document, ElementSelection, Selection
from document.model import Model
from geometry.element import (
    ArcTo,
    ClosePath,
    Color,
    CurveTo,
    Ellipse,
    Fill,
    Group,
    Layer,
    Line,
    LineTo,
    Mask,
    MoveTo,
    Path,
    Polygon,
    Polyline,
    QuadTo,
    Rect,
    ReferenceElem,
    SmoothCurveTo,
    SmoothQuadTo,
    Stroke,
    Text,
    Transform,
    TransformedElem,
)
from geometry.svg import _matrix_value, document_to_svg, svg_to_document
from geometry.test_json import _element_json, parse_element_json


def _r(*, rx: float = 1.0, ry: float = 0.5, opacity: float = 1.0,
       transform: Transform | None = None) -> Rect:
    return Rect(
        x=1.0, y=1.0, width=4.0, height=2.0, rx=rx, ry=ry,
        stroke=Stroke(color=Color.BLACK, width=1.0),
        opacity=opacity, transform=transform, id="child",
    )


def _off(child, m: Transform, **kw) -> TransformedElem:
    return TransformedElem(child=child, matrix=m, scale_strokes=False, **kw)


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

    # A live copy has no coordinates to hold a scale that keeps its stroke.
    kept = TransformedElem(child=ReferenceElem(target="o"), matrix=Transform.scale(2.0, 3.0), scale_strokes=False)
    held = Model(document=Document(
        layers=(Layer(name="Layer 1", children=(kept,)),),
        selection=Selection((ElementSelection.all((0, 0)),)),
    ))
    Controller(held).release_transform()
    assert held.document.layers[0].children == (kept,)
    assert not held.can_undo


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


def test_o_path_maps_every_command():
    p = Path(d=(
        MoveTo(1.0, 1.0),
        LineTo(2.0, 1.0),
        CurveTo(1.0, 2.0, 2.0, 2.0, 3.0, 1.0),
        QuadTo(4.0, 2.0, 5.0, 1.0),
        SmoothCurveTo(6.0, 2.0, 7.0, 1.0),
        SmoothQuadTo(8.0, 1.0),
        ClosePath(),
    ))
    m = Transform.translate(5.0, 7.0).multiply(Transform.scale(2.0, 3.0))
    assert _off(p, m).released() == Path(d=(
        MoveTo(7.0, 10.0),
        LineTo(9.0, 10.0),
        CurveTo(7.0, 13.0, 9.0, 13.0, 11.0, 10.0),
        QuadTo(13.0, 13.0, 15.0, 10.0),
        SmoothCurveTo(17.0, 13.0, 19.0, 10.0),
        SmoothQuadTo(21.0, 10.0),
        ClosePath(),
    ))


def test_p_line_polyline_polygon_and_group_map_geometry():
    s = Transform.scale(2.0, 3.0)
    line = Line(
        x1=1.0, y1=1.0, x2=3.0, y2=2.0,
        stroke=Stroke(color=Color.BLACK, width=1.0),
        transform=Transform.scale(2.0, 2.0),
    )
    assert _off(line, s).released() == Line(
        x1=4.0, y1=6.0, x2=12.0, y2=12.0,
        stroke=Stroke(color=Color.BLACK, width=2.0),
    )

    pline = Polyline(points=((0.0, 0.0), (1.0, 2.0)))
    assert _off(pline, s).released() == Polyline(
        points=((0.0, 0.0), (2.0, 6.0)),
    )

    poly = Polygon(points=((0.0, 0.0), (1.0, 0.0), (0.0, 1.0)))
    assert _off(poly, s).released() == Polygon(
        points=((0.0, 0.0), (2.0, 0.0), (0.0, 3.0)),
    )

    grp = Group(children=(poly,), transform=Transform.translate(1.0, 1.0))
    assert _off(grp, s).released() == Group(
        children=(Polygon(points=((2.0, 3.0), (4.0, 3.0), (2.0, 6.0))),),
    )


def test_q_sheared_rect_to_path_preserves_paint_and_scales_dashes():
    fill = Fill(color=Color.BLACK)
    mask = Mask(subtree=Group())
    rect = Rect(
        x=1.0, y=1.0, width=4.0, height=2.0,
        fill=fill,
        stroke=Stroke(color=Color.BLACK, width=1.0, dash_pattern=(2.0, 1.0)),
        opacity=0.5,
        transform=Transform.scale(2.0, 2.0),
        mask=mask,
        name="r",
        id="child",
    )
    assert _off(rect, Transform.shear(0.5, 0.0)).released() == Path(
        d=(
            MoveTo(3.0, 2.0),
            LineTo(11.0, 2.0),
            LineTo(13.0, 6.0),
            LineTo(5.0, 6.0),
            ClosePath(),
        ),
        fill=fill,
        stroke=Stroke(color=Color.BLACK, width=2.0, dash_pattern=(4.0, 2.0)),
        opacity=0.5,
        mask=mask,
        name="r",
        id="child",
    )


def test_r_ellipse_zero_rotation_has_no_transform_and_scales_stroke():
    el = Ellipse(
        cx=0.0, cy=0.0, rx=2.0, ry=1.0,
        stroke=Stroke(color=Color.BLACK, width=1.0),
        transform=Transform.scale(2.0, 2.0),
    )
    assert _off(el, Transform.scale(2.0, 3.0)).released() == Ellipse(
        cx=0.0, cy=0.0, rx=8.0, ry=6.0,
        stroke=Stroke(color=Color.BLACK, width=2.0),
    )


def test_s_mirrored_rect_keeps_positive_radii():
    assert _off(_r(), Transform.scale(-2.0, 3.0)).released() == Rect(
        x=-10.0, y=3.0, width=8.0, height=6.0, rx=2.0, ry=1.5,
        stroke=Stroke(color=Color.BLACK, width=1.0),
        id="child",
    )


def test_t_unmapped_element_keeps_composed_transform():
    s = Transform.scale(2.0, 3.0)
    t = Text(x=1.0, y=2.0, content="a")
    assert _off(t, s).released() == Text(x=1.0, y=2.0, content="a", transform=s)

    own = Transform.translate(1.0, 1.0)
    t_own = Text(x=1.0, y=2.0, content="a", transform=own)
    assert _off(t_own, s).released() == Text(
        x=1.0, y=2.0, content="a", transform=s.multiply(own),
    )


def test_u_svg_transform_order_common_attrs_and_multi_child_refusal():
    child = Rect(
        x=3.0, y=3.0, width=12.0, height=12.0,
        stroke=Stroke(color=Color.BLACK, width=3.0),
        id="c",
    )
    own = Transform.translate(6.0, 9.0)
    mat = Transform.scale(2.0, 3.0)
    w = _off(
        child, mat,
        transform=own, id="w", name="wrap", opacity=0.5, locked=True,
    )
    doc = Document(layers=(Layer(name="Layer 1", children=(w,)),))
    svg = document_to_svg(doc)
    assert f' transform="{_matrix_value(own)}"' in svg
    assert svg_to_document(svg).layers == doc.layers
    w_on = TransformedElem(
        child=child, matrix=mat, scale_strokes=True,
        transform=own, id="w", name="wrap", opacity=0.5, locked=True,
    )
    svg_on = document_to_svg(Document(layers=(Layer(name="Layer 1", children=(w_on,)),)))
    assert f' transform="{_matrix_value(own.multiply(mat))}"' in svg_on

    two_children = (
        '<svg xmlns="http://www.w3.org/2000/svg"'
        ' xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape">\n'
        '  <g inkscape:groupmode="layer" inkscape:label="L">\n'
        '    <g data-jas-live="transformed" data-jas-scale-strokes="false"'
        ' transform="matrix(2,0,0,3,0,0)">\n'
        '      <rect x="4" y="4" width="16" height="16"/>\n'
        '      <rect x="40" y="4" width="16" height="16"/>\n'
        '    </g>\n'
        '  </g>\n'
        '</svg>'
    )
    elem = svg_to_document(two_children).get_element((0, 0))
    assert isinstance(elem, Group) and len(elem.children) == 2


def test_u2_row594_scale_strokes_off_saves_drawn_geometry_and_round_trips():
    child = Rect(
        x=3.0, y=3.0, width=12.0, height=12.0,
        fill=Fill(color=Color.BLACK),
        stroke=Stroke(color=Color.BLACK, width=3.0),
        id="c",
    )
    w = _off(child, Transform.scale(2.0, 3.0))
    doc = Document(layers=(Layer(name="Layer 1", children=(w,)),))
    svg = document_to_svg(doc)
    open_tag = next(l for l in svg.splitlines() if 'data-jas-live="transformed"' in l)
    assert ' transform="' not in open_tag, svg
    assert '<rect x="8" y="12" width="32" height="48"' in svg, svg
    assert 'data-jas-transformed-source="true"' in svg, svg
    assert svg.count('id="c"') == 1, svg
    # Opening a legacy wrapper with id on child hoists id onto the wrapper.
    hoisted_child = dataclasses.replace(child, id=None)
    expected_w = _off(hoisted_child, Transform.scale(2.0, 3.0), id="c")
    assert svg_to_document(svg).layers == (Layer(name="Layer 1", children=(expected_w,)),)

    moved = _off(child, Transform.scale(2.0, 3.0), transform=Transform.translate(6.0, 9.0), id="w")
    doc2 = Document(layers=(Layer(name="Layer 1", children=(moved,)),))
    svg2 = document_to_svg(doc2)
    open2 = next(l for l in svg2.splitlines() if 'data-jas-live="transformed"' in l)
    assert f' transform="{_matrix_value(Transform.translate(6.0, 9.0))}"' in open2, svg2
    assert svg_to_document(svg2).layers == doc2.layers

    sheared = _off(child, Transform.shear(0.5, 0.0))
    doc3 = Document(layers=(Layer(name="Layer 1", children=(sheared,)),))
    svg3 = document_to_svg(doc3)
    assert '<path d="' in svg3, svg3
    expected_sheared = _off(hoisted_child, Transform.shear(0.5, 0.0), id="c")
    assert svg_to_document(svg3).layers == (Layer(name="Layer 1", children=(expected_sheared,)),)


def test_v_test_json_wrapper_common_fields_and_missing_matrix():
    w = TransformedElem(
        child=_r(),
        matrix=Transform.scale(2.0, 3.0),
        scale_strokes=True,
        id="w",
        name="wrap",
        opacity=0.5,
        locked=True,
        transform=Transform.translate(1.0, 2.0),
    )
    raw = json.loads(_element_json(w))
    assert parse_element_json(raw) == w
    raw.pop("matrix")
    with pytest.raises(ValueError, match="no matrix"):
        parse_element_json(raw)


def test_w_quarter_turn_arc_rotates_x_rotation_exactly():
    p = Path(d=(
        MoveTo(0.0, 0.0),
        ArcTo(rx=2.0, ry=1.0, x_rotation=0.0, large_arc=False, sweep=True,
              x=4.0, y=0.0),
    ))
    q = Transform(a=0.0, b=1.0, c=-1.0, d=0.0)
    assert _off(p, q).released() == Path(d=(
        MoveTo(0.0, 0.0),
        ArcTo(rx=2.0, ry=1.0, x_rotation=90.0, large_arc=False, sweep=True,
              x=0.0, y=4.0),
    ))


def test_x_svg_off_wrapper_around_live_copy_emits_drawn_fallback():
    """Item 310: a live copy wrapped in TransformedElem(scale_strokes=False)
    must emit its mapped drawn stand-in before the hidden source group so
    foreign SVG viewers paint it, while round-tripping the live copy intact
    and without duplicating the original's id."""
    orig = Rect(
        x=15.0, y=15.0, width=45.0, height=30.0,
        fill=Fill(color=Color.BLACK),
        stroke=Stroke(color=Color.BLACK, width=2.0),
        id="t",
    )
    copy = ReferenceElem(target="t", transform=Transform.translate(60.0, 45.0))
    wrapped = _off(copy, Transform.scale(2.0, 1.5), id="w")
    doc = Document(layers=(Layer(name="Layer 1", children=(orig, wrapped)),))
    svg = document_to_svg(doc)

    # Visible drawn stand-in appears inside the transformed wrapper BEFORE the
    # hidden source group (so foreign viewers draw the scaled copy, not nothing).
    wrapper_body = svg.split('data-jas-live="transformed"', 1)[1]
    before_source, after_source = wrapper_body.split('data-jas-transformed-source="true"', 1)
    assert "<rect " in before_source, svg
    assert '<use href="#t"' in after_source, svg
    # Original's id must NOT be duplicated in the drawn stand-in.
    assert svg.count('id="t"') == 1, svg
    # Re-opening restores the exact TransformedElem(ReferenceElem) live wrapper.
    reopened = svg_to_document(svg)
    assert reopened.layers[0].children[1] == wrapped

    # Dangling live copy: emits no broken stand-in, keeps hidden source.
    dangling = _off(ReferenceElem(target="missing"), Transform.scale(2.0, 1.5), id="wd")
    svg_d = document_to_svg(Document(layers=(Layer(name="Layer 1", children=(dangling,)),)))
    d_before = svg_d.split('data-jas-live="transformed"', 1)[1].split('data-jas-transformed-source="true"', 1)[0]
    assert "<rect " not in d_before and "<use " not in d_before, svg_d
