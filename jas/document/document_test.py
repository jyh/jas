from absl.testing import absltest

from geometry.element import Group, Layer, Line, Rect, Circle, ReferenceElem
from document.document import Document


class DocumentTest(absltest.TestCase):

    def test_default_document(self):
        doc = Document()
        self.assertEqual(len(doc.layers), 1)

    def test_empty_document(self):
        doc = Document()
        self.assertEqual(doc.bounds(), (0, 0, 0, 0))

    def test_single_layer(self):
        layer = Layer(children=(Rect(x=0, y=0, width=10, height=10),), name="Layer 1")
        doc = Document(layers=(layer,))
        self.assertEqual(doc.bounds(), (0, 0, 10, 10))

    def test_multiple_layers(self):
        l1 = Layer(children=(Rect(x=0, y=0, width=10, height=10),), name="Background")
        l2 = Layer(children=(Circle(cx=50, cy=50, r=5),), name="Foreground")
        doc = Document(layers=(l1, l2))
        self.assertEqual(doc.bounds(), (0, 0, 55, 55))

    def test_document_immutable(self):
        doc = Document(layers=())
        with self.assertRaises(AttributeError):
            doc.layers = ()

    def test_document_layers_accessible(self):
        l1 = Layer(children=(), name="A")
        l2 = Layer(children=(), name="B")
        doc = Document(layers=(l1, l2))
        self.assertEqual(len(doc.layers), 2)
        self.assertEqual(doc.layers[0].name, "A")
        self.assertEqual(doc.layers[1].name, "B")


class EffectiveLockedTest(absltest.TestCase):
    """`Document.effective_locked` ORs `locked` down the path, as
    `effective_visibility` folds visibility (LAYER_STRUCTURE.md section 13:
    a child cannot be unlocked inside a locked parent). Mirrors the Rust
    `effective_locked_ors_down_the_path`."""

    def _doc(self, layer_locked=False, group_locked=False, leaf_locked=False):
        group = Group(children=(Rect(x=0, y=0, width=1, height=1),
                                Rect(x=2, y=0, width=1, height=1, locked=leaf_locked)),
                      locked=group_locked)
        return Document(layers=(Layer(children=(Rect(x=5, y=5, width=1, height=1), group),
                                      locked=layer_locked),))

    def test_nothing_locked(self):
        doc = self._doc()
        for path in ((0,), (0, 0), (0, 1), (0, 1, 0), (0, 1, 1)):
            self.assertFalse(doc.effective_locked(path), path)

    def test_the_leaf_own_flag(self):
        doc = self._doc(leaf_locked=True)
        self.assertTrue(doc.effective_locked((0, 1, 1)))
        for path in ((0,), (0, 1), (0, 1, 0)):
            self.assertFalse(doc.effective_locked(path), path)

    def test_a_container_flag_reaches_every_descendant(self):
        doc = self._doc(group_locked=True)
        for path in ((0, 1), (0, 1, 0), (0, 1, 1)):
            self.assertTrue(doc.effective_locked(path), path)
        self.assertFalse(doc.effective_locked((0, 0)))
        doc = self._doc(layer_locked=True)
        for path in ((0,), (0, 0), (0, 1), (0, 1, 0), (0, 1, 1)):
            self.assertTrue(doc.effective_locked(path), path)

    def test_addresses_that_name_no_artwork(self):
        self.assertFalse(self._doc().effective_locked(()))
        self.assertFalse(self._doc(layer_locked=True).effective_locked((7,)))
        # An out-of-range CHILD index still inherits what the walk already saw.
        self.assertTrue(self._doc(layer_locked=True).effective_locked((0, 9)))


class SelectionTest(absltest.TestCase):

    def setUp(self):
        rect = Rect(x=0, y=0, width=10, height=10)
        circle = Circle(cx=50, cy=50, r=5)
        group = Group(children=(Line(x1=0, y1=0, x2=1, y2=1),))
        self.layer0 = Layer(children=(rect, circle, group), name="L0")
        self.layer1 = Layer(children=(rect,), name="L1")
        self.doc = Document(layers=(self.layer0, self.layer1))

    def test_default_selection_empty(self):
        self.assertEqual(self.doc.selection, frozenset())

    def test_selection_immutable(self):
        with self.assertRaises(AttributeError):
            self.doc.selection = frozenset()

    def test_selection_with_paths(self):
        sel = frozenset({(0, 0), (0, 1)})
        doc = Document(layers=self.doc.layers, selection=sel)
        self.assertEqual(doc.selection, sel)

    # get_element

    def test_get_element_layer(self):
        elem = self.doc.get_element((0,))
        self.assertIs(elem, self.layer0)

    def test_get_element_child(self):
        elem = self.doc.get_element((0, 1))
        self.assertIsInstance(elem, Circle)

    def test_get_element_nested(self):
        elem = self.doc.get_element((0, 2, 0))
        self.assertIsInstance(elem, Line)

    def test_get_element_empty_path_raises(self):
        with self.assertRaises(ValueError):
            self.doc.get_element(())

    def test_get_element_layer_out_of_range_raises_value_error(self):
        with self.assertRaises(ValueError):
            self.doc.get_element((99,))

    def test_get_element_child_out_of_range_raises_value_error(self):
        with self.assertRaises(ValueError):
            self.doc.get_element((0, 99))

    def test_get_element_nested_child_out_of_range_raises_value_error(self):
        with self.assertRaises(ValueError):
            self.doc.get_element((0, 2, 99))

    # get_element_opt — total variant: None instead of ValueError on a stale
    # or out-of-range path (mirrors Rust's Option and OCaml's get_element_opt).

    def test_get_element_opt_valid_returns_element(self):
        self.assertIs(self.doc.get_element_opt((0,)), self.layer0)
        self.assertIsInstance(self.doc.get_element_opt((0, 1)), Circle)
        self.assertIsInstance(self.doc.get_element_opt((0, 2, 0)), Line)

    def test_get_element_opt_empty_path_returns_none(self):
        self.assertIsNone(self.doc.get_element_opt(()))

    def test_get_element_opt_layer_out_of_range_returns_none(self):
        self.assertIsNone(self.doc.get_element_opt((99,)))

    def test_get_element_opt_child_out_of_range_returns_none(self):
        self.assertIsNone(self.doc.get_element_opt((0, 99)))

    def test_get_element_opt_nested_child_out_of_range_returns_none(self):
        self.assertIsNone(self.doc.get_element_opt((0, 2, 99)))

    def test_get_element_opt_descend_into_non_group_returns_none(self):
        # (0, 0) is a Rect, not a Group — descending further is a stale path.
        self.assertIsNone(self.doc.get_element_opt((0, 0, 0)))

    # replace_element

    def test_replace_element_child(self):
        new_rect = Rect(x=5, y=5, width=20, height=20)
        doc2 = self.doc.replace_element((0, 0), new_rect)
        self.assertEqual(doc2.get_element((0, 0)), new_rect)
        # original unchanged
        self.assertEqual(self.doc.get_element((0, 0)), Rect(x=0, y=0, width=10, height=10))

    def test_replace_element_nested(self):
        new_line = Line(x1=1, y1=2, x2=3, y2=4)
        doc2 = self.doc.replace_element((0, 2, 0), new_line)
        self.assertEqual(doc2.get_element((0, 2, 0)), new_line)

    def test_replace_element_preserves_other_children(self):
        new_rect = Rect(x=99, y=99, width=1, height=1)
        doc2 = self.doc.replace_element((0, 0), new_rect)
        self.assertIsInstance(doc2.get_element((0, 1)), Circle)
        self.assertIsInstance(doc2.get_element((0, 2)), Group)

    def test_replace_element_preserves_other_layers(self):
        new_rect = Rect(x=99, y=99, width=1, height=1)
        doc2 = self.doc.replace_element((0, 0), new_rect)
        self.assertEqual(doc2.layers[1], self.layer1)

    def test_replace_element_preserves_selection(self):
        sel = frozenset({(0, 1)})
        doc = Document(layers=self.doc.layers, selection=sel)
        doc2 = doc.replace_element((0, 0), Rect(x=1, y=1, width=2, height=2))
        self.assertEqual(doc2.selection, sel)

    def test_replace_element_empty_path_raises(self):
        with self.assertRaises(ValueError):
            self.doc.replace_element((), Rect(x=0, y=0, width=1, height=1))

    def test_replace_element_returns_layer_type(self):
        new_rect = Rect(x=1, y=1, width=2, height=2)
        doc2 = self.doc.replace_element((0, 0), new_rect)
        self.assertIsInstance(doc2.layers[0], Layer)


class DocumentResolvedBoundsTest(absltest.TestCase):
    """`Document.bounds()` skips what occupies nothing and measures a symbol
    instance by its resolved target, mirroring Rust's `Document::bounds` and
    Swift's `Document.bounds`."""

    def test_empty_layer_first_and_last_are_skipped(self):
        rect_layer = Layer(children=(Rect(x=100, y=100, width=50, height=50),))
        empty = Layer(children=())
        self.assertEqual(
            Document(layers=(empty, rect_layer)).bounds(),
            (100, 100, 50, 50),
        )
        self.assertEqual(
            Document(layers=(rect_layer, empty)).bounds(),
            (100, 100, 50, 50),
        )

    def test_two_empty_layers_return_zero_box(self):
        doc = Document(layers=(Layer(children=()), Layer(children=())))
        self.assertEqual(doc.bounds(), (0, 0, 0, 0))

    def test_instance_resolves_target_without_inventing_origin(self):
        # Twin of Rust's `document_bounds_must_not_invent_a_point_at_the_origin`.
        doc = Document(
            layers=(Layer(children=(ReferenceElem(target="m1", id="i1"),)),),
            symbols=(Rect(x=5, y=7, width=10, height=20, id="m1"),),
        )
        self.assertEqual(doc.bounds(), (5, 7, 10, 20))

    def test_union_skips_what_resolves_to_nothing(self):
        # Twin of Rust's `document_bounds_union_skips_what_resolves_to_nothing`.
        doc = Document(
            layers=(
                Layer(
                    children=(
                        ReferenceElem(target="m1", id="i1"),
                        ReferenceElem(target="gone", id="i2"),
                        Rect(x=100, y=100, width=10, height=10),
                    ),
                ),
            ),
            symbols=(Rect(x=5, y=7, width=10, height=20, id="m1"),),
        )
        self.assertEqual(doc.bounds(), (5, 7, 105, 103))

    def test_document_to_svg_viewbox_skips_empty_layer(self):
        import xml.etree.ElementTree as ET
        from geometry.svg import document_to_svg

        rect_layer = Layer(children=(Rect(x=100, y=100, width=50, height=50),))
        doc_with_empty = Document(layers=(Layer(children=()), rect_layer))
        doc_alone = Document(layers=(rect_layer,))

        vb_with_empty = ET.fromstring(document_to_svg(doc_with_empty)).get("viewBox")
        vb_alone = ET.fromstring(document_to_svg(doc_alone)).get("viewBox")
        self.assertTrue(vb_with_empty)
        self.assertTrue(vb_alone)
        self.assertEqual(vb_with_empty, vb_alone)


if __name__ == "__main__":
    absltest.main()
