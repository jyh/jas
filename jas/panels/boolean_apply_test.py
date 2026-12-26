"""Tests for panels.boolean_apply — compound-shape menu dispatch.

Mirrors jas_dioxus/src/document/controller.rs:
- make_compound_shape_wraps_selection_in_one_live_element
- release_compound_shape_restores_operands
- expand_compound_shape_replaces_with_polygons
"""

import dataclasses

from absl.testing import absltest

from document.document import Document, ElementSelection
from document.model import Model
from geometry.element import (
    Color, CompoundOperation, CompoundShape, Fill, Group, Layer, Polygon, Rect,
    Transform, TransformedElem,
)
from panels.boolean_apply import (
    BooleanOptions,
    apply_compound_creation,
    apply_destructive_boolean,
    apply_expand_compound_shape,
    apply_make_compound_shape,
    apply_release_compound_shape,
    apply_repeat_boolean_operation,
    collapse_collinear_points,
)


def _rect(x, y, w=10, h=10):
    return Rect(x=x, y=y, width=w, height=h)


def _model_with_rects(rects, selected_paths):
    layer = Layer(children=tuple(rects))
    selection = frozenset(
        ElementSelection.all(tuple(p)) for p in selected_paths
    )
    doc = Document(layers=(layer,), selection=selection)
    return Model(document=doc)


class MakeCompoundShapeTest(absltest.TestCase):

    def test_wraps_selection_in_one_compound(self):
        rects = [_rect(0, 0), _rect(5, 0)]
        model = _model_with_rects(rects, [(0, 0), (0, 1)])
        apply_make_compound_shape(model)
        children = model.document.layers[0].children
        self.assertEqual(len(children), 1)
        self.assertIsInstance(children[0], CompoundShape)

    def test_selection_is_new_compound(self):
        rects = [_rect(0, 0), _rect(5, 0)]
        model = _model_with_rects(rects, [(0, 0), (0, 1)])
        apply_make_compound_shape(model)
        self.assertEqual(len(model.document.selection), 1)

    def test_less_than_two_is_noop(self):
        rects = [_rect(0, 0)]
        model = _model_with_rects(rects, [(0, 0)])
        apply_make_compound_shape(model)
        children = model.document.layers[0].children
        self.assertEqual(len(children), 1)
        self.assertIsInstance(children[0], Rect)


class ReleaseCompoundShapeTest(absltest.TestCase):

    def test_restores_operands(self):
        rects = [_rect(0, 0), _rect(5, 0)]
        model = _model_with_rects(rects, [(0, 0), (0, 1)])
        apply_make_compound_shape(model)
        apply_release_compound_shape(model)
        children = model.document.layers[0].children
        self.assertEqual(len(children), 2)
        self.assertIsInstance(children[0], Rect)
        self.assertIsInstance(children[1], Rect)

    def test_selection_is_released_operands(self):
        rects = [_rect(0, 0), _rect(5, 0)]
        model = _model_with_rects(rects, [(0, 0), (0, 1)])
        apply_make_compound_shape(model)
        apply_release_compound_shape(model)
        self.assertEqual(len(model.document.selection), 2)


class ExpandCompoundShapeTest(absltest.TestCase):

    def test_replaces_with_polygons(self):
        # Two overlapping 10x10 rects; Union evaluates to one merged
        # polygon. Expand emits one Polygon element.
        rects = [_rect(0, 0), _rect(5, 0)]
        model = _model_with_rects(rects, [(0, 0), (0, 1)])
        apply_make_compound_shape(model)
        apply_expand_compound_shape(model)
        children = model.document.layers[0].children
        self.assertEqual(len(children), 1)
        self.assertIsInstance(children[0], Polygon)


class DestructiveBooleanTest(absltest.TestCase):
    """Tests for the six implemented destructive ops."""

    def _two_overlapping(self):
        rects = [_rect(0, 0), _rect(5, 0)]
        return _model_with_rects(rects, [(0, 0), (0, 1)])

    def _count(self, model):
        return len(model.document.layers[0].children)

    def test_union_produces_one_polygon(self):
        m = self._two_overlapping()
        apply_destructive_boolean(m, "union")
        self.assertEqual(self._count(m), 1)
        self.assertIsInstance(m.document.layers[0].children[0], Polygon)

    def test_intersection_produces_one_polygon(self):
        m = self._two_overlapping()
        apply_destructive_boolean(m, "intersection")
        self.assertEqual(self._count(m), 1)

    def test_exclude_produces_two_polygons(self):
        m = self._two_overlapping()
        apply_destructive_boolean(m, "exclude")
        self.assertEqual(self._count(m), 2)

    def test_subtract_front_consumes_front(self):
        m = self._two_overlapping()
        apply_destructive_boolean(m, "subtract_front")
        self.assertEqual(self._count(m), 1)

    def test_subtract_back_consumes_back(self):
        m = self._two_overlapping()
        apply_destructive_boolean(m, "subtract_back")
        self.assertEqual(self._count(m), 1)

    def test_crop_uses_frontmost_as_mask(self):
        m = self._two_overlapping()
        apply_destructive_boolean(m, "crop")
        self.assertEqual(self._count(m), 1)

    def test_unknown_op_is_noop(self):
        m = self._two_overlapping()
        before = self._count(m)
        apply_destructive_boolean(m, "nonexistent")
        self.assertEqual(self._count(m), before)


class CompoundCreationTest(absltest.TestCase):
    """Tests for Alt+click compound-creating variants."""

    def _model(self):
        rects = [_rect(0, 0), _rect(5, 0)]
        return _model_with_rects(rects, [(0, 0), (0, 1)])

    def test_union_compound_uses_union_operation(self):
        m = self._model()
        apply_compound_creation(m, "union")
        cs = m.document.layers[0].children[0]
        self.assertIsInstance(cs, CompoundShape)
        self.assertEqual(cs.operation, CompoundOperation.UNION)

    def test_subtract_front_compound_uses_subtract_front(self):
        m = self._model()
        apply_compound_creation(m, "subtract_front")
        cs = m.document.layers[0].children[0]
        self.assertEqual(cs.operation, CompoundOperation.SUBTRACT_FRONT)

    def test_intersection_compound_uses_intersection(self):
        m = self._model()
        apply_compound_creation(m, "intersection")
        cs = m.document.layers[0].children[0]
        self.assertEqual(cs.operation, CompoundOperation.INTERSECTION)

    def test_exclude_compound_uses_exclude(self):
        m = self._model()
        apply_compound_creation(m, "exclude")
        cs = m.document.layers[0].children[0]
        self.assertEqual(cs.operation, CompoundOperation.EXCLUDE)

    def test_unknown_op_is_noop(self):
        m = self._model()
        apply_compound_creation(m, "nonexistent")
        # No compound shape created; rects still there.
        self.assertEqual(len(m.document.layers[0].children), 2)


class DivideTrimMergeTest(absltest.TestCase):
    """Tests for DIVIDE / TRIM / MERGE — phase 9e.

    DIVIDE splits the union into region pieces labeled by the
    frontmost covering operand. TRIM subtracts each operand's later
    operands from itself. MERGE runs TRIM then unions same-fill
    survivors (per BOOLEAN.md §Operand and paint rules)."""

    def _rect(self, x, y, w=10, h=10, fill=None):
        return Rect(x=x, y=y, width=w, height=h, fill=fill)

    def _fill(self, r, g, b):
        return Fill(color=Color.rgb(r, g, b))

    def _model(self, rects, selected):
        layer = Layer(children=tuple(rects))
        sel = frozenset(
            ElementSelection.all(tuple(p)) for p in selected
        )
        doc = Document(layers=(layer,), selection=sel)
        return Model(document=doc)

    def test_divide_two_overlapping_produces_three_fragments(self):
        # Back (0,0,10,10) and front (5,0,10,10): regions back-only,
        # overlap, front-only = 3 fragments.
        rects = [self._rect(0, 0), self._rect(5, 0)]
        m = self._model(rects, [(0, 0), (0, 1)])
        apply_destructive_boolean(m, "divide")
        self.assertEqual(len(m.document.layers[0].children), 3)
        for c in m.document.layers[0].children:
            self.assertIsInstance(c, Polygon)

    def test_divide_disjoint_keeps_two(self):
        rects = [self._rect(0, 0), self._rect(20, 0)]
        m = self._model(rects, [(0, 0), (0, 1)])
        apply_destructive_boolean(m, "divide")
        self.assertEqual(len(m.document.layers[0].children), 2)

    def test_trim_two_overlapping_keeps_two(self):
        # TRIM: back gets back-only region; front is untouched.
        rects = [self._rect(0, 0), self._rect(5, 0)]
        m = self._model(rects, [(0, 0), (0, 1)])
        apply_destructive_boolean(m, "trim")
        self.assertEqual(len(m.document.layers[0].children), 2)

    def test_trim_fully_covered_operand_vanishes(self):
        # Front fully covers back — back's trimmed region is empty.
        rects = [self._rect(0, 0), self._rect(0, 0, 20, 20)]
        m = self._model(rects, [(0, 0), (0, 1)])
        apply_destructive_boolean(m, "trim")
        # Only the front survives.
        self.assertEqual(len(m.document.layers[0].children), 1)

    def test_merge_matching_fills_combine(self):
        red = self._fill(1.0, 0.0, 0.0)
        # TRIM would produce back-only + front, both red → MERGE unions.
        rects = [self._rect(0, 0, fill=red), self._rect(5, 0, fill=red)]
        m = self._model(rects, [(0, 0), (0, 1)])
        apply_destructive_boolean(m, "merge")
        self.assertEqual(len(m.document.layers[0].children), 1)

    def test_merge_mismatched_fills_stay_separate(self):
        red = self._fill(1.0, 0.0, 0.0)
        blue = self._fill(0.0, 0.0, 1.0)
        rects = [self._rect(0, 0, fill=red), self._rect(5, 0, fill=blue)]
        m = self._model(rects, [(0, 0), (0, 1)])
        apply_destructive_boolean(m, "merge")
        self.assertEqual(len(m.document.layers[0].children), 2)

    def test_merge_none_fill_never_matches(self):
        # Both None → MERGE does not combine them.
        rects = [self._rect(0, 0), self._rect(5, 0)]
        m = self._model(rects, [(0, 0), (0, 1)])
        apply_destructive_boolean(m, "merge")
        self.assertEqual(len(m.document.layers[0].children), 2)


class ProductStaysWithItsOperandsTest(absltest.TestCase):

    def test_a_product_stays_in_the_group_of_its_operands(self):
        # It was put in the layer around the group, at the group's place.
        from geometry.element import Group
        square = lambda x: Rect(x=x, y=0, width=10, height=10)
        group = Group(children=(square(50), square(0), square(5), square(90)))
        doc = Document(layers=(Layer(name="L", children=(square(200), group)),))
        model = Model(document=doc)
        model.set_document_unbracketed(dataclasses.replace(doc, selection=frozenset(
            {ElementSelection.all((0, 1, 1)), ElementSelection.all((0, 1, 2))})))
        apply_destructive_boolean(model, "union", BooleanOptions())
        outer = model.document.layers[0].children
        self.assertEqual([type(e).__name__ for e in outer], ["Rect", "Group"])
        self.assertEqual([e.bounds()[0::2] for e in outer[1].children], [(50, 10), (0, 15), (90, 10)])
        self.assertEqual([es.path for es in model.document.selection], [(0, 1, 1)])


class CompoundStaysInItsGroupTest(absltest.TestCase):
    """Make, Release and Expand put their result into the operands' OWN parent,
    at any depth, as both apps do (`..._stays_in_the_group` and
    `expand_compounds_in_two_groups_selects_each_where_it_lies` of
    test_fixtures/actions/compound_layer_actions.json)."""

    def _model(self, *groups, selected):
        """One layer: a plain rect, then the groups."""
        m = _model_with_rects([_rect(90, 0)], selected)
        layer = m.document.layers[0]
        layer = dataclasses.replace(
            layer, children=layer.children + tuple(Group(children=tuple(g)) for g in groups))
        return Model(document=dataclasses.replace(m.document, layers=(layer,)))

    def _shape(self, elem):
        if isinstance(elem, (Group, Layer)):
            return [self._shape(c) for c in elem.children]
        return type(elem).__name__

    def _state(self, m):
        return self._shape(m.document.layers[0]), sorted(es.path for es in m.document.selection)

    def test_make_release_expand_inside_a_group(self):
        m = self._model([_rect(0, 0), _rect(50, 0), _rect(5, 0)], selected=[(0, 1, 0), (0, 1, 2)])
        apply_make_compound_shape(m)
        self.assertEqual(self._state(m), (["Rect", ["CompoundShape", "Rect"]], [(0, 1, 0)]))
        apply_release_compound_shape(m)
        self.assertEqual(self._state(m), (["Rect", ["Rect", "Rect", "Rect"]], [(0, 1, 0), (0, 1, 1)]))
        apply_make_compound_shape(m)
        apply_expand_compound_shape(m)
        self.assertEqual(self._state(m), (["Rect", ["Polygon", "Rect"]], [(0, 1, 0)]))

    def test_compounds_in_two_groups_each_where_it_lies(self):
        cs = CompoundShape(operation=CompoundOperation.UNION, operands=(_rect(0, 0), _rect(50, 0)))
        for act, name in ((apply_release_compound_shape, "Rect"), (apply_expand_compound_shape, "Polygon")):
            m = self._model([_rect(0, 0), cs], [cs, cs], selected=[(0, 1, 1), (0, 2, 0), (0, 2, 1)])
            act(m)
            self.assertEqual(self._state(m), (["Rect", ["Rect", name, name], [name] * 4], [
                (0, 1, 1), (0, 1, 2), (0, 2, 0), (0, 2, 1), (0, 2, 2), (0, 2, 3)]))

    def test_a_compound_before_a_group_that_holds_another(self):
        """The first one's two parts push the group on, and the second one's
        parts are selected where they lie; a path selected twice counts once."""
        cs = CompoundShape(operation=CompoundOperation.UNION, operands=(_rect(0, 0), _rect(50, 0)))
        for act, name in ((apply_release_compound_shape, "Rect"), (apply_expand_compound_shape, "Polygon")):
            m = _model_with_rects([cs, Group(children=(cs,))], [(0, 0), (0, 0), (0, 1, 0)])
            act(m)
            self.assertEqual(self._state(m), ([name, name, [name, name]], [
                (0, 0), (0, 1), (0, 2, 0), (0, 2, 1)]))


class WrappedCompoundShapeTest(absltest.TestCase):
    """Release and expand on a CompoundShape inside a TransformedElem wrapper
    splice into ``deletion_target(cs_path)``'s parent, compose the wrapper's
    scale via ``keep_place``, and shift later wrapped compounds' ``moved``
    entries when an earlier compound replaces 1 slot with N != 1 parts."""

    def _wrapped(self, sx, sy, x2=5):
        cs = CompoundShape(
            operation=CompoundOperation.UNION,
            operands=(_rect(0, 0), _rect(x2, 0)),
        )
        return TransformedElem(
            child=cs,
            matrix=Transform.scale(sx, sy),
            scale_strokes=False,
        )

    def test_release_wrapped_compound_splices_into_wrapper_parent(self):
        m = _model_with_rects([self._wrapped(2.0, 3.0), _rect(90, 0)], [(0, 0, 0)])
        apply_release_compound_shape(m)
        children = m.document.layers[0].children
        self.assertEqual([type(c).__name__ for c in children], ["Rect", "Rect", "Rect"])
        self.assertEqual(children[0].transform, Transform.scale(2.0, 3.0))
        self.assertEqual(children[1].transform, Transform.scale(2.0, 3.0))
        self.assertIsNone(children[2].transform)
        self.assertEqual(sorted(es.path for es in m.document.selection), [(0, 0), (0, 1)])

    def test_expand_wrapped_compound_splices_into_wrapper_parent(self):
        m = _model_with_rects([self._wrapped(2.0, 3.0), _rect(90, 0)], [(0, 0, 0)])
        apply_expand_compound_shape(m)
        children = m.document.layers[0].children
        self.assertEqual([type(c).__name__ for c in children], ["Polygon", "Rect"])
        self.assertEqual(children[0].transform, Transform.scale(2.0, 3.0))
        self.assertIsNone(children[1].transform)
        self.assertEqual(sorted(es.path for es in m.document.selection), [(0, 0)])

    def test_release_two_wrapped_compounds_shifts_later_moved_entries(self):
        m = _model_with_rects(
            [self._wrapped(2.0, 3.0), self._wrapped(4.0, 5.0)],
            [(0, 0, 0), (0, 1, 0)],
        )
        apply_release_compound_shape(m)
        children = m.document.layers[0].children
        self.assertEqual([type(c).__name__ for c in children], ["Rect", "Rect", "Rect", "Rect"])
        self.assertEqual(
            [c.transform for c in children],
            [
                Transform.scale(2.0, 3.0),
                Transform.scale(2.0, 3.0),
                Transform.scale(4.0, 5.0),
                Transform.scale(4.0, 5.0),
            ],
        )
        self.assertEqual(
            sorted(es.path for es in m.document.selection),
            [(0, 0), (0, 1), (0, 2), (0, 3)],
        )


class BooleanOptionsTest(absltest.TestCase):
    """Tests for BooleanOptions threading and collinear collapse."""

    def test_defaults_are_the_declared_state_defaults(self):
        # `BooleanOptions()` is what a boolean run with no explicit options
        # uses -- the reference's `boolean_union` verb among them -- so its
        # defaults are the spec's, read from workspace/state.yaml rather than
        # typed here. Rust's `BooleanOptions::default()` and Swift's init
        # agree with the yaml; this default said True until 2026-09-22 and
        # the reference collapsed seam points both ports keep.
        import os
        import yaml
        state_yaml = os.path.join(
            os.path.dirname(__file__), "..", "..", "workspace", "state.yaml")
        with open(state_yaml) as f:
            declared = yaml.safe_load(f)["state"]
        options = BooleanOptions()
        for key, field in (
                ("boolean_precision", "precision"),
                ("boolean_remove_redundant_points", "remove_redundant_points"),
                ("boolean_divide_remove_unpainted", "divide_remove_unpainted")):
            with self.subTest(key=key):
                self.assertEqual(getattr(options, field),
                                 declared[key]["default"])

    def test_collapse_collinear_points_drops_midpoint(self):
        # Triangle with a collinear midpoint on one edge.
        ring = [(0, 0), (5, 0), (10, 0), (10, 10), (0, 10)]
        collapsed = collapse_collinear_points(ring, tol=0.01)
        # (5, 0) sits exactly on the line (0,0)→(10,0); should drop.
        self.assertNotIn((5, 0), collapsed)

    def test_collapse_preserves_triangle_corners(self):
        ring = [(0, 0), (10, 0), (5, 10)]
        collapsed = collapse_collinear_points(ring, tol=0.01)
        self.assertEqual(len(collapsed), 3)

    def test_remove_redundant_points_disabled_keeps_all(self):
        rects = [_rect(0, 0), _rect(5, 0)]
        m = _model_with_rects(rects, [(0, 0), (0, 1)])
        options = BooleanOptions(remove_redundant_points=False)
        apply_destructive_boolean(m, "union", options)
        polygon = m.document.layers[0].children[0]
        # Union of two overlapping rects: with collapse off, rough
        # rect output keeps its 4+ vertices.
        self.assertGreaterEqual(len(polygon.points), 4)

    def test_divide_remove_unpainted_drops_unfilled(self):
        # Both rects have no fill/stroke → DIVIDE normally produces
        # 3 fragments; with divide_remove_unpainted all drop.
        rects = [_rect(0, 0), _rect(5, 0)]
        m = _model_with_rects(rects, [(0, 0), (0, 1)])
        options = BooleanOptions(divide_remove_unpainted=True)
        apply_destructive_boolean(m, "divide", options)
        self.assertEqual(len(m.document.layers[0].children), 0)


class RepeatBooleanOpTest(absltest.TestCase):
    """Tests for apply_repeat_boolean_operation."""

    def _rects(self):
        return [_rect(0, 0), _rect(5, 0)]

    def test_repeat_destructive_replays_op(self):
        m = _model_with_rects(self._rects(), [(0, 0), (0, 1)])
        apply_repeat_boolean_operation(m, "union")
        self.assertEqual(len(m.document.layers[0].children), 1)
        self.assertIsInstance(m.document.layers[0].children[0], Polygon)

    def test_repeat_compound_replays_compound_creation(self):
        m = _model_with_rects(self._rects(), [(0, 0), (0, 1)])
        apply_repeat_boolean_operation(m, "intersection_compound")
        cs = m.document.layers[0].children[0]
        self.assertIsInstance(cs, CompoundShape)
        self.assertEqual(cs.operation, CompoundOperation.INTERSECTION)

    def test_repeat_none_is_noop(self):
        m = _model_with_rects(self._rects(), [(0, 0), (0, 1)])
        apply_repeat_boolean_operation(m, None)
        self.assertEqual(len(m.document.layers[0].children), 2)

    def test_repeat_empty_string_is_noop(self):
        m = _model_with_rects(self._rects(), [(0, 0), (0, 1)])
        apply_repeat_boolean_operation(m, "")
        self.assertEqual(len(m.document.layers[0].children), 2)


if __name__ == "__main__":
    absltest.main()
