"""The hit test hits painted geometry, not a bounding box.

The law is `transcripts/SELECTION_TOOL.md` § Hit test: painted geometry.
Each case below names the clause it pins. Distances are chosen well
inside or well outside `HIT_TOLERANCE` (3) so a case does not rest on
a boundary the three ports might round differently.
"""

from __future__ import annotations

import os
import sys

_JAS_DIR = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", "jas"))
if _JAS_DIR not in sys.path:
    sys.path.insert(0, _JAS_DIR)

import json
import pathlib

from document.document import Document
from geometry.test_json import document_to_test_json
from geometry.element import (
    ClosePath, Ellipse, Color, CompoundShape, CompoundOperation, Fill,
    FillRule, Group, Layer, Line, LineTo, MoveTo, Path, Polyline, Rect,
    Stroke, StrokeAlign, Text, Transform, TransformedElem, Visibility,
)

from workspace_interpreter import doc_primitives, hit_law

RED = Fill(color=Color.BLACK)
INK = Stroke(color=Color.BLACK, width=2.0)


def _doc(children, layer_vis, layer_transform=None):
    return Document(layers=(Layer(name="L", children=tuple(children),
                                  visibility=layer_vis,
                                  transform=layer_transform),))


def _hit(children, x, y, *, layer_vis=Visibility.PREVIEW, deep=False, layer_transform=None, zoom=1.0):
    with doc_primitives.with_doc(_doc(children, layer_vis, layer_transform), zoom):
        r = (doc_primitives.hit_test_deep if deep else doc_primitives.hit_test)(x, y)
    return None if r is None else tuple(r)


# Every _check is also a row of the SHARED corpus the Rust and Swift ports
# replay (test_fixtures/algorithms/painted_hit.json). The expectation is
# written here, by hand, from the law; the reference must agree with it,
# and the corpus file must equal what these rows produce.
_RECORDING: list | None = None


def _check(children, x, y, *, expect, layer_vis=Visibility.PREVIEW, deep=False, layer_transform=None, zoom=1.0):
    got = _hit(children, x, y, layer_vis=layer_vis, deep=deep, layer_transform=layer_transform, zoom=zoom)
    assert got == expect, f"hit at ({x}, {y}) deep={deep} zoom={zoom}: got {got}, law says {expect}"
    if _RECORDING is not None:
        _RECORDING.append({
            "document": json.loads(document_to_test_json(_doc(children, layer_vis, layer_transform))),
            "x": float(x), "y": float(y), "deep": deep,
            "expect": None if expect is None else list(expect),
            **({} if zoom == 1.0 else {"zoom": zoom}),
        })


def test_tolerance_is_three():
    assert hit_law.HIT_TOLERANCE == 3.0


# ── Fill ─────────────────────────────────────────────────


def test_filled_rect_is_hit_in_its_middle():
    _check([Rect(x=0, y=0, width=40, height=40, fill=RED)], 20, 20, expect=(0, 0))


def test_unfilled_rect_is_not_hit_in_its_middle():
    # The owner's own example.
    _check([Rect(x=0, y=0, width=40, height=40, stroke=INK)], 20, 20, expect=None)


def test_unpainted_rect_is_never_hit():
    r = Rect(x=0, y=0, width=40, height=40)
    _check([r], 20, 20, expect=None)
    _check([r], 0, 20, expect=None)


def test_filled_circle_misses_the_corner_of_its_box():
    # An Ellipse with rx == ry: the active ports read <circle> as one, and
    # the shared corpus's documents must parse in every port.
    c = Ellipse(cx=20, cy=20, rx=20, ry=20, fill=RED)
    _check([c], 20, 20, expect=(0, 0))
    _check([c], 2, 2, expect=None)


def test_open_polyline_fills_as_if_closed():
    p = Polyline(points=((0, 0), (40, 0), (40, 40)), fill=RED)
    _check([p], 30, 10, expect=(0, 0))   # inside the closed triangle
    _check([p], 10, 30, expect=None)     # the other half of the box


def test_even_odd_path_leaves_a_hole():
    square = lambda x0, s: (MoveTo(x0, x0), LineTo(x0 + s, x0),
                            LineTo(x0 + s, x0 + s), LineTo(x0, x0 + s), ClosePath())
    d = square(0, 60) + square(20, 20)
    eo = Path(d=d, fill=RED, fill_rule=FillRule.EVENODD)
    nz = Path(d=d, fill=RED, fill_rule=FillRule.NONZERO)
    _check([eo], 30, 30, expect=None)
    _check([eo], 10, 10, expect=(0, 0))
    _check([nz], 30, 30, expect=(0, 0))


# ── Stroke ───────────────────────────────────────────────


def test_unfilled_rect_is_hit_on_and_near_its_stroke():
    r = Rect(x=0, y=0, width=40, height=40, stroke=INK)
    _check([r], 0, 20, expect=(0, 0))
    # width/2 + tolerance = 4: 3.5 in is a hit, 6 in is not.
    _check([r], 3.5, 20, expect=(0, 0))
    _check([r], -3.5, 20, expect=(0, 0))
    _check([r], 6, 20, expect=None)


def test_an_inside_stroke_paints_a_full_width_band():
    wide = Stroke(color=Color.BLACK, width=8.0, align=StrokeAlign.INSIDE)
    r = Rect(x=0, y=0, width=40, height=40, stroke=wide)
    # width + tolerance = 11; centred it would be 7.
    _check([r], 9, 20, expect=(0, 0))
    _check([r], 14, 20, expect=None)


def test_a_line_is_hit_only_near_itself():
    ln = Line(x1=0, y1=40, x2=40, y2=0, stroke=INK)
    _check([ln], 20, 20, expect=(0, 0))
    _check([ln], 10, 10, expect=None)    # inside the box, far from the line


def test_a_line_over_a_filled_rect_does_not_steal_its_middle():
    # The case that raised the question: a line group drawn over a
    # rect took every click inside the rect, because its box covers it.
    rect = Rect(x=0, y=0, width=72, height=72, fill=RED)
    grp = Group(children=(Line(x1=0, y1=72, x2=72, y2=0, stroke=INK),))
    _check([rect, grp], 20, 20, expect=(0, 0))
    _check([rect, grp], 36, 36, expect=(0, 1))


# ── Outline mode ─────────────────────────────────────────


def test_outline_mode_ignores_fill():
    r = Rect(x=0, y=0, width=40, height=40, fill=RED)
    _check([r], 20, 20, layer_vis=Visibility.OUTLINE, expect=None)
    _check([r], 1, 20, layer_vis=Visibility.OUTLINE, expect=(0, 0))


def test_outline_mode_ignores_stroke_width():
    fat = Stroke(color=Color.BLACK, width=20.0)
    r = Rect(x=0, y=0, width=40, height=40, stroke=fat)
    _check([r], 8, 20, expect=(0, 0))
    _check([r], 8, 20, layer_vis=Visibility.OUTLINE, expect=None)


def test_outline_mode_hits_an_unpainted_outline():
    r = Rect(x=0, y=0, width=40, height=40)
    _check([r], 40, 20, layer_vis=Visibility.OUTLINE, expect=(0, 0))


def test_outline_mode_set_on_the_element_itself():
    r = Rect(x=0, y=0, width=40, height=40, fill=RED, visibility=Visibility.OUTLINE)
    _check([r], 20, 20, expect=None)


def test_text_is_hit_by_its_box_even_in_outline_mode():
    # Area text: its box is its own width and height, so no font
    # measurement (and no Qt) is involved.
    t = Text(x=0, y=0, content="Hello", width=100.0, height=20.0)
    assert t.bounds() == (0, 0, 100.0, 20.0)
    _check([t], 50, 10, expect=(0, 0))
    _check([t], 50, 10, layer_vis=Visibility.OUTLINE, expect=(0, 0))
    _check([t], 50, 30, expect=None)


# ── Groups, transforms, locks ────────────────────────────


def test_a_group_passes_clicks_through_its_empty_interior():
    under = Rect(x=0, y=0, width=100, height=100, fill=RED)
    grp = Group(children=(Rect(x=0, y=0, width=10, height=10, fill=RED),
                          Rect(x=90, y=90, width=10, height=10, fill=RED)))
    _check([under, grp], 50, 50, expect=(0, 0))
    _check([under, grp], 5, 5, expect=(0, 1))


def test_deep_hit_returns_the_painted_leaf():
    grp = Group(children=(Rect(x=0, y=0, width=40, height=40, fill=RED),
                          Rect(x=0, y=0, width=40, height=40, stroke=INK)))
    # The unfilled rect is on top, but only its edge is painted.
    _check([grp], 20, 20, deep=True, expect=(0, 0, 0))
    _check([grp], 0, 20, deep=True, expect=(0, 0, 1))


def test_an_element_transform_moves_what_is_hit():
    r = Rect(x=0, y=0, width=20, height=20, fill=RED,
             transform=Transform.translate(100, 0))
    _check([r], 110, 10, expect=(0, 0))
    _check([r], 10, 10, expect=None)


def test_a_group_transform_reaches_its_children():
    grp = Group(children=(Rect(x=0, y=0, width=20, height=20, fill=RED),),
                transform=Transform.translate(0, 100))
    _check([grp], 10, 110, expect=(0, 0))
    _check([grp], 10, 10, expect=None)
    _check([grp], 10, 110, deep=True, expect=(0, 0, 0))


def test_a_locked_child_inside_a_group_is_not_hit():
    grp = Group(children=(Rect(x=0, y=0, width=20, height=20, fill=RED, locked=True),))
    _check([grp], 10, 10, expect=None)
    _check([grp], 10, 10, deep=True, expect=None)


def test_an_invisible_child_inside_a_group_is_not_hit():
    grp = Group(children=(Rect(x=0, y=0, width=20, height=20, fill=RED,
                               visibility=Visibility.INVISIBLE),))
    _check([grp], 10, 10, expect=None)


def _compound(**paint):
    a = Rect(x=0, y=0, width=40, height=40, fill=RED)
    b = Rect(x=10, y=10, width=20, height=20, fill=RED)
    return CompoundShape(operation=CompoundOperation.SUBTRACT_FRONT,
                         operands=(a, b), **paint)


def test_a_compound_shape_hits_its_evaluated_area():
    # NOT in the shared corpus: test_json omits a compound's own paint in
    # every port, so the corpus can only carry the outline case below. The
    # Rust and Swift ports pin this one in their own unit tests.
    global _RECORDING
    saved, _RECORDING = _RECORDING, None
    try:
        cs = _compound(fill=RED)
        _check([cs], 5, 5, expect=(0, 0))
        _check([cs], 20, 20, expect=None)    # the hole
    finally:
        _RECORDING = saved


def test_a_compound_shape_in_outline_mode_hits_both_rings():
    cs = _compound()
    _check([cs], 0, 20, expect=(0, 0), layer_vis=Visibility.OUTLINE)
    _check([cs], 10, 20, expect=(0, 0), layer_vis=Visibility.OUTLINE)   # the hole's edge
    _check([cs], 5, 5, expect=None, layer_vis=Visibility.OUTLINE)
    _check([cs], 20, 20, expect=None, layer_vis=Visibility.OUTLINE)


def test_open_subpaths_are_not_joined():
    # Two separate strokes; nothing is painted between their ends.
    d = (MoveTo(0, 0), LineTo(40, 0), MoveTo(0, 40), LineTo(40, 40))
    p = Path(d=d, stroke=INK)
    _check([p], 20, 0, expect=(0, 0))
    _check([p], 20, 40, expect=(0, 0))
    _check([p], 20, 20, expect=None)   # the join 40,0 → 0,40 would pass here


# ── Document-unit tolerance under scale (row 886) ────────


def test_tolerance_stays_three_doc_units_at_scale_10():
    # Hollow rect [10, 20]x[10, 20] with stroke width 2 (reach 1), scaled 10x:
    # edges at [100, 200], painted stroke extends 10 doc units outside (to 90),
    # plus 3 doc units tolerance -> hit to 87, miss past 87.
    r = Rect(x=10, y=10, width=10, height=10, stroke=INK,
             transform=Transform.scale(10, 10))
    _check([r], 88, 150, expect=(0, 0))   # 2 doc units past painted stroke
    _check([r], 85, 150, expect=None)     # 5 doc units past painted stroke
    _check([r], 65, 150, expect=None)     # 25 doc units past painted stroke
    _check([r], 112, 150, expect=(0, 0))  # 2 doc units inside painted stroke
    _check([r], 115, 150, expect=None)    # 5 doc units inside painted stroke
    # Outline mode ignores stroke width: 3 doc units from x=100 alone.
    _check([r], 98, 150, layer_vis=Visibility.OUTLINE, expect=(0, 0))
    _check([r], 95, 150, layer_vis=Visibility.OUTLINE, expect=None)


def test_tolerance_stays_three_doc_units_at_scale_0_1():
    # Hollow rect [10, 20]x[10, 20] with stroke width 2 (reach 1), scaled 0.1x:
    # edges at [1, 2], painted stroke extends 0.1 doc units outside (to 0.9),
    # plus 3 doc units tolerance -> hit to -2.1, miss past -2.1.
    r = Rect(x=10, y=10, width=10, height=10, stroke=INK,
             transform=Transform.scale(0.1, 0.1))
    _check([r], 0.0, 1.5, expect=(0, 0))   # 0.9 doc units past painted stroke
    _check([r], -1.5, 1.5, expect=(0, 0))  # 2.4 doc units past painted stroke
    _check([r], -4.0, 1.5, expect=None)    # 4.9 doc units past painted stroke
    # Outline mode: 3 doc units from x=1 alone.
    _check([r], -1.0, 1.5, layer_vis=Visibility.OUTLINE, expect=(0, 0))
    _check([r], -4.0, 1.5, layer_vis=Visibility.OUTLINE, expect=None)


def test_tolerance_stays_three_doc_units_under_unequal_scale():
    # Hollow rect [10, 20]x[100, 200] with stroke width 2 (reach 1), scaled (10, 0.1):
    # doc edges at x in [100, 200], y in [10, 20].
    # Left edge stroke reaches 10 doc units horizontally (+3 -> 13);
    # top edge stroke reaches 0.1 doc units vertically (+3 -> 3.1).
    r = Rect(x=10, y=100, width=10, height=100, stroke=INK,
             transform=Transform.scale(10, 0.1))
    _check([r], 88, 15, expect=(0, 0))    # 12 left of x=100 (2 past 10-unit stroke)
    _check([r], 85, 15, expect=None)      # 15 left of x=100 (5 past 10-unit stroke)
    _check([r], 150, 8, expect=(0, 0))    # 2 above y=10 (1.9 past 0.1-unit stroke)
    _check([r], 150, 5, expect=None)      # 5 above y=10 (4.9 past 0.1-unit stroke)
    # Diagonal line (0,0)-(10,10) with reach 1, scaled (10, 1): doc (0,0)-(100,10).
    # Normal stroke half-width = 10*sqrt(2)/sqrt(101) ~= 1.407 (+3 -> 4.407).
    # Endcap at (0,0) reaches 10 doc units along -x (+3 -> 13).
    ln = Line(x1=0, y1=0, x2=10, y2=10, stroke=INK,
              transform=Transform.scale(10, 1))
    _check([ln], 49.65, 8.48, expect=(0, 0))  # ~3.5 doc units normal from (50, 5)
    _check([ln], 49.5, 10.0, expect=None)     # ~5.0 doc units normal from (50, 5)
    _check([ln], -12, 0, expect=(0, 0))       # 2 doc units past endcap at -10
    _check([ln], -15, 0, expect=None)         # 5 doc units past endcap at -10


def test_tolerance_stays_three_doc_units_through_scaled_ancestors_and_wrappers():
    hollow = Rect(x=10, y=10, width=10, height=10, stroke=INK)
    # Scaled group (normal and deep hit)
    grp = Group(children=(hollow,), transform=Transform.scale(10, 10))
    _check([grp], 88, 150, expect=(0, 0))
    _check([grp], 85, 150, expect=None)
    _check([grp], 88, 150, deep=True, expect=(0, 0, 0))
    _check([grp], 85, 150, deep=True, expect=None)
    # Scaled layer
    _check([hollow], 88, 150, layer_transform=Transform.scale(10, 10), expect=(0, 0))
    _check([hollow], 85, 150, layer_transform=Transform.scale(10, 10), expect=None)
    # TransformedElem with scale_strokes=True at 10x and 0.1x
    w10 = TransformedElem(child=hollow, matrix=Transform.scale(10, 10), scale_strokes=True)
    _check([w10], 88, 150, expect=(0, 0))
    _check([w10], 85, 150, expect=None)
    w01 = TransformedElem(child=hollow, matrix=Transform.scale(0.1, 0.1), scale_strokes=True)
    _check([w01], 0.0, 1.5, expect=(0, 0))
    _check([w01], -4.0, 1.5, expect=None)


def test_tolerance_stays_three_doc_units_under_shear():
    # Vertical line (0,0)-(0,10) with stroke width 2 (reach 1), sheared by kx=5:
    # doc line (0,0)-(50,10), normal half-width = 1/sqrt(26) ~= 0.196 (+3 -> 3.196).
    ln = Line(x1=0, y1=0, x2=0, y2=10, stroke=INK, transform=Transform.shear(5.0, 0.0))
    # 2 doc units normal to midpoint (25, 5) along (-1, 5)/sqrt(26) -> (24.61, 6.96)
    _check([ln], 24.61, 6.96, expect=(0, 0))
    # 5 doc units normal to midpoint (25, 5) -> (24.02, 9.90)
    _check([ln], 24.02, 9.90, expect=None)
    # Along centerline past (0,0): (-5, -1) is on the endcap boundary; (-10, -2) is 5.1 past it.
    _check([ln], -5.0, -1.0, expect=(0, 0))
    _check([ln], -10.0, -2.0, expect=None)
    # Off-axis endcap clicks under shear (s12 != 0, exercises eigensolver + bisection).
    _check([ln], -4.0, 2.0, expect=(0, 0))
    _check([ln], -8.0, 4.0, expect=None)
    _check([ln], -4.0, -2.0, expect=(0, 0))
    _check([ln], -10.0, -4.0, expect=None)


def test_tolerance_endcaps_nested_transforms_and_degenerate_segments():
    # Vertical-major unequal scale (1, 10) on horizontal line (0,0)-(10,0):
    # exercises s11 < s22 branch and off-axis ellipse bisection.
    ln = Line(x1=0, y1=0, x2=10, y2=0, stroke=INK, transform=Transform.scale(1.0, 10.0))
    _check([ln], -2.0, 8.0, expect=(0, 0))
    _check([ln], -5.0, 8.0, expect=None)
    # Nested transforms (both group and element transform non-identity: compose_to_doc).
    r = Rect(x=10, y=10, width=10, height=10, stroke=INK,
             transform=Transform.scale(5.0, 5.0))
    grp = Group(children=(r,), transform=Transform.scale(2.0, 2.0))
    _check([grp], 88, 150, expect=(0, 0))
    _check([grp], 85, 150, expect=None)
    # Zero-length segment and single-point subpath under unequal scale (10, 1).
    zln = Line(x1=10, y1=10, x2=10, y2=10, stroke=INK, transform=Transform.scale(10.0, 1.0))
    _check([zln], 88, 10, expect=(0, 0))
    _check([zln], 85, 10, expect=None)
    pt = Path(d=(MoveTo(10, 10),), stroke=INK, transform=Transform.scale(10.0, 1.0))
    _check([pt], 88, 10, expect=(0, 0))
    _check([pt], 85, 10, expect=None)
    _check([pt], 98, 10, layer_vis=Visibility.OUTLINE, expect=(0, 0))
    _check([pt], 95, 10, layer_vis=Visibility.OUTLINE, expect=None)
    # TransformedElem carrying its own transform on top of its matrix.
    w = TransformedElem(
        child=Rect(x=10, y=10, width=10, height=10, stroke=INK),
        matrix=Transform.scale(5.0, 5.0),
        scale_strokes=True,
        transform=Transform.scale(2.0, 2.0),
    )
    _check([w], 88, 150, expect=(0, 0))
    _check([w], 85, 150, expect=None)


def test_a_click_on_a_scaled_stroke_itself():
    # Line (0,0)-(10,0) with reach 1, scaled 10x: doc (0,0)-(100,0), reach 10,
    # round at both ends (row 890: no case clicked the stroke's own middle).
    ln = Line(x1=0, y1=0, x2=10, y2=0, stroke=INK, transform=Transform.scale(10, 10))
    _check([ln], 50, 5, expect=(0, 0))     # on the stroke, 5 from its middle line
    _check([ln], 50, 0, expect=(0, 0))     # on the middle line
    r = Rect(x=10, y=10, width=10, height=10, stroke=INK,
             transform=Transform.scale(10, 10))
    _check([r], 95, 150, expect=(0, 0))    # on the left edge's stroke
    # Past the second end, straight on: the stroke reaches 110.
    _check([ln], 112, 0, expect=(0, 0))    # 2 past it
    _check([ln], 115, 0, expect=None)      # 5 past it
    # Past the second end and to the side: 16 from (100, 0), so 6 past the
    # round end, though only 1.6 above the line that the long side lies on.
    _check([ln], 111, 11.6, expect=None)
    _check([ln], 90, 11.6, expect=(0, 0))  # the same height, beside the long side


def test_a_round_end_scaled_unevenly_is_an_ellipse():
    # Line (0,0)-(10,0) with reach 1, scaled (40, 2): the round end at (0, 0) is
    # an ellipse of 40 by 2. Its nearest point to (-40, 2.5) is (-39.4, 0.35),
    # 2.24 away, and to (-40, 6) it is 5.6 away.
    ln = Line(x1=0, y1=0, x2=10, y2=0, stroke=INK, transform=Transform.scale(40, 2))
    _check([ln], -40, 2.5, expect=(0, 0))
    _check([ln], -40, 6, expect=None)


def test_a_turned_shape_in_an_unevenly_scaled_group():
    # Line (0,0)-(10,0) turned to (0,0)-(0,10), in a group scaled (10, 1): the
    # group stretches the turned line's thickness, 10 to each side, not its length.
    ln = Line(x1=0, y1=0, x2=10, y2=0, stroke=INK, transform=Transform(0, 1, -1, 0, 0, 0))
    grp = Group(children=(ln,), transform=Transform.scale(10, 1))
    _check([grp], 12, 5, expect=(0, 0))    # 2 past the side
    _check([grp], 15, 5, expect=None)      # 5 past the side
    _check([grp], 0, 13, expect=(0, 0))    # 2 past the second end, which reaches 11
    _check([grp], 0, 16, expect=None)      # 5 past it


def test_clicks_that_tell_small_faults_apart():
    # Found by a search over random clicks, one or more for each small fault of
    # the distance that the cases above did not see; every expectation was
    # measured by brute force too, and holds a quarter of a unit either way.
    fat = Stroke(color=Color.BLACK, width=6.0)
    corner = ((0, 0), (20, 0), (20, 20))
    turned, sheared = Transform(0, 1, -1, 0, 0, 0), Transform(1, 0, -3, 1, 0, 0)
    skewed = Transform(3, -4, -0.8, 0.6, 20, 0)

    def two_lines(t, stroke=INK):
        return Path(d=(MoveTo(0, 0), LineTo(20, 0), LineTo(20, 20), MoveTo(40, 0), LineTo(40, 20)),
                    stroke=stroke, transform=t)

    def square(stroke, t=None):
        return Rect(x=10, y=10, width=10, height=10, stroke=stroke, transform=t)

    def wrap(child, own, matrix, scale_strokes):
        return TransformedElem(child=child, matrix=matrix, scale_strokes=scale_strokes, transform=own)

    for elem, x, y, hit in (
        (Group(children=(Polyline(points=corner, stroke=INK, transform=Transform.scale(40, 20)),),
               transform=skewed), 33.0, -6.5, True),
        (Line(x1=10, y1=10, x2=10, y2=10, stroke=fat, transform=Transform.scale(10, 2)), 99.5, 9.5, False),
        (square(fat, sheared), -4.5, 15.0, False),
        (wrap(square(fat), Transform.scale(2, 0.1), sheared, True), -18.0, -4.0, False),
        (Line(x1=0, y1=0, x2=10, y2=10, stroke=fat, transform=Transform.scale(5, 10)), 48.5, 52.0, True),
        (Polyline(points=corner, stroke=INK, transform=Transform(1, 0, 1, 1, 0, 0)), 31.5, 12.5, True),
        (square(fat, Transform(0.6, -4, -0.8, 0.6, 20, -30)), -0.5, -54.5, False),
        (Group(children=(square(INK, Transform.scale(0.5, 2)),),
               transform=Transform(1, 0, 1, 1, 0, 0)), 29.0, 16.0, True),
        (Group(children=(Polyline(points=corner, stroke=fat, transform=turned),),
               transform=Transform(3, -4, -0.8, 0.6, 0, -30)), -14.0, -11.0, True),
        (two_lines(Transform(3, -4, -0.8, 0.6, 20, -30), fat), 12.5, -25.5, True),
        (square(INK, Transform(3, -4, -0.8, 0.6, 20, -30)), 78.0, -110.5, False),
        (square(fat, Transform(0.6, 0.8, 8, 0.6, 20, -30)), 180.0, -18.0, False),
        # The stroke is kept: the wrapper's own transform scales it, the matrix does not.
        (wrap(two_lines(turned), Transform(3, 0.8, 8, 0.6, 0, 0), Transform.scale(0.5, 1), False), 16.5, 2.0, True),
        (wrap(two_lines(sheared), Transform.scale(5, 20), Transform(1, 0, 20, 1, 0, 0), False), 517.5, 127.0, False),
        # Stretched so far one way that the round end is a line of 100,000.
        (Line(x1=0, y1=0, x2=10, y2=0, stroke=INK, transform=Transform.scale(1e5, 1e-4)), -100002, 0, True),
        (Line(x1=0, y1=0, x2=10, y2=0, stroke=INK, transform=Transform.scale(1e5, 1e-4)), -100005, 0, False),
    ):
        _check([elem], x, y, expect=(0, 0) if hit else None)


def test_the_tolerance_is_three_pixels_of_the_screen():
    line = Line(x1=0, y1=0, x2=100, y2=0, stroke=INK)
    # The band is half the stroke's width and three pixels, which are 0.75
    # points at 400 % and 12 at 25 %.
    half = INK.width / 2
    for zoom, near, far in ((4.0, half + 0.7, half + 0.8), (0.25, half + 11.9, half + 12.1)):
        for deep in (False, True):
            _check([line], 50, near, expect=(0, 0), zoom=zoom, deep=deep)
            _check([line], 50, far, expect=None, zoom=zoom, deep=deep)
    # A fill is hit where it is, at any zoom, and the view scales nothing else.
    box = Rect(x=10, y=10, width=10, height=10, fill=RED)
    _check([box], 19.9, 15, expect=(0, 0), zoom=4.0)
    _check([box], 20.1, 15, expect=None, zoom=0.25)
    # In a scaled group the three pixels are still of the screen.
    grown = Group(children=(Rect(x=10, y=10, width=10, height=10, stroke=INK),), transform=Transform.scale(10, 10))
    edge = 100 - 10 * half
    _check([grown], edge - 0.7, 150, expect=(0, 0), zoom=4.0)
    _check([grown], edge - 0.8, 150, expect=None, zoom=4.0)


def test_tolerance_stays_three_doc_units_with_isolation_root():
    global _RECORDING
    saved, _RECORDING = _RECORDING, None
    try:
        hollow = Rect(x=10, y=10, width=10, height=10, stroke=INK)
        grp = Group(children=(hollow,), transform=Transform.scale(10, 10))
        with doc_primitives.with_doc(_doc([grp], Visibility.PREVIEW)):
            assert doc_primitives.hit_test(88, 150, root=[0, 0]) == [0, 0, 0]
            assert doc_primitives.hit_test(85, 150, root=[0, 0]) is None
    finally:
        _RECORDING = saved


# ── The shared corpus ────────────────────────────────────

CORPUS = (pathlib.Path(__file__).resolve().parents[2]
          / "test_fixtures" / "algorithms" / "painted_hit.json")


def _record_all():
    global _RECORDING
    cases = []
    for name, fn in sorted(globals().items()):
        if not (name.startswith("test_") and callable(fn)) or name.startswith("test_the_shared"):
            continue
        _RECORDING = []
        try:
            fn()
        finally:
            rows, _RECORDING = _RECORDING, None
        for i, row in enumerate(rows):
            cases.append({"name": f"{name[5:]}#{i}", **row})
    return cases


def _corpus_text(cases) -> str:
    return json.dumps({
        "_doc": ("Generated from workspace_interpreter/tests/test_hit_law.py, whose "
                 "expectations are hand-written from transcripts/SELECTION_TOOL.md "
                 "§ Hit test: painted geometry. Regenerate with "
                 "JAS_WRITE_HIT_CORPUS=1 pytest that file; never edit by hand."),
        "cases": cases,
    }, indent=1, sort_keys=True) + "\n"


def test_the_shared_corpus_is_current():
    text = _corpus_text(_record_all())
    if os.environ.get("JAS_WRITE_HIT_CORPUS") == "1":
        with open(CORPUS, "w", encoding="utf-8", newline="") as f:
            f.write(text)
    assert CORPUS.read_text(encoding="utf-8") == text, "regenerate: JAS_WRITE_HIT_CORPUS=1 pytest " + __file__
    # Anti-vacuity: the corpus carries every row this file checks.
    assert len(json.loads(text)["cases"]) >= 128
