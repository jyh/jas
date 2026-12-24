"""The swap of the fill and the stroke (Shift+X): each selected element
exchanges its OWN two paints (actions.yaml ``swap_fill_stroke``, STROKE.md)."""

from __future__ import annotations

import dataclasses
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from document.controller import Controller
from document.document import ElementSelection, Selection
from document.model import Model
from geometry.element import Arrowhead, Line, Stroke, TransformedElem, is_closed_shape, swap_paint
from geometry.svg import svg_to_document

FIXTURE = os.path.join(os.path.dirname(__file__), "..", "..", "test_fixtures", "svg", "swap_paint_kinds.svg")

# One paint and no inside: the swap would take a line away, so nothing moves.
# (A copy's missing paint is its original's, not none.)
LEFT_ALONE = {f"{kind}-{one}" for kind in ("polyline", "open", "half", "late", "copy") for one in ("fill", "stroke")} | {
    "line-stroke", "line-none", "grad-open-stroke"}


def _swapped(presses: int, only: "str | None" = None):
    """The fixture's elements by id before and after so many presses."""
    with open(FIXTURE, encoding="utf-8") as f:
        model = Model(document=svg_to_document(f.read()))
    ctrl = Controller(model=model)
    ctrl.select_all()
    before = {e.id: e for e in _elements(model.document)}
    for _ in range(presses):
        ctrl.swap_selection_paint()
    return before, {e.id: e for e in _elements(model.document)}, model


def _elements(doc):
    def walk(e):
        if not hasattr(e, "children"):
            yield e
        for c in getattr(e, "children", ()):
            yield from walk(c)
    return [e for layer in doc.layers for e in walk(layer)]  # a group has no paint


def _wears(e):
    return e.child if isinstance(e, TransformedElem) else e


class SwapPaintTest(unittest.TestCase):

    def test_both_paints_exchange_their_colours_and_keep_the_rest(self):
        before, after, _ = _swapped(1)
        asked = 0
        for eid, old in before.items():
            if not eid.endswith("-both"):
                continue
            old, new = _wears(old), _wears(after[eid])
            self.assertEqual(new.fill, dataclasses.replace(old.fill, color=old.stroke.color), eid)
            self.assertEqual(new.stroke, dataclasses.replace(old.stroke, color=old.fill.color), eid)
            asked += 1
        self.assertEqual(asked, 17)

    def test_one_paint_moves_over_with_its_opacity(self):
        before, after, _ = _swapped(1)
        asked = 0
        for eid, old in before.items():
            if eid in LEFT_ALONE or not eid.endswith(("-fill", "-stroke")):
                continue
            old, new = _wears(old), _wears(after[eid])
            if eid.endswith("-fill"):
                self.assertIsNone(new.fill, eid)
                self.assertEqual((new.stroke.color, new.stroke.opacity, new.stroke.width),
                                 (old.fill.color, old.fill.opacity, 1.0), eid)
            else:
                self.assertIsNone(new.stroke, eid)
                self.assertEqual((new.fill.color, new.fill.opacity), (old.stroke.color, old.stroke.opacity), eid)
            asked += 1
        self.assertEqual(asked, 24)

    def test_what_has_no_inside_and_one_paint_is_left_alone(self):
        before, after, _ = _swapped(1)
        for eid in LEFT_ALONE:
            self.assertEqual(before[eid], after[eid], eid)
        self.assertFalse(is_closed_shape(Line(0, 0, 1, 1)))

    def test_a_gradient_goes_with_its_colour(self):
        before, after, _ = _swapped(1)
        for eid in ("grad-fill-over-solid", "grad-fill-alone", "grad-stroke-alone", "grad-on-each",
                    "grad-fill-beside-a-solid", "grad-stroke-without-solid"):
            old, new = before[eid], after[eid]
            self.assertEqual((new.fill_gradient, new.stroke_gradient), (old.stroke_gradient, old.fill_gradient), eid)
        # A stroke's gradient is drawn on a solid stroke alone, so one that
        # comes without a solid brings the colour of its first stop.
        self.assertEqual(after["grad-fill-alone"].stroke.color.to_hex(), "ff0000")
        beside = after["grad-fill-beside-a-solid"]
        self.assertEqual((beside.stroke.color.to_hex(), beside.stroke.width), ("ff0000", 2.25))
        self.assertEqual(after["grad-stroke-without-solid"].fill.color.to_hex(), "00ff00")

    def test_each_range_of_a_text_exchanges_what_it_wears(self):
        before, after, _ = _swapped(1)

        def worn(e):
            own = lambda t, p: None if t == "none" else p if t is None else t
            return [(t.content, *(p and p.color.to_hex() for p in (own(t.fill, e.fill), own(t.stroke, e.stroke))))
                    for t in e.tspans]
        for eid in ("ranges", "ranges-plain", "ranges-on-a-path"):
            self.assertEqual(worn(after[eid]), [(c, s, f) for c, f, s in worn(before[eid])], eid)
        # What a range has in common with its element it does not say again.
        self.assertIsNone(after["ranges"].tspans[0].fill)
        self.assertIsNone(after["ranges"].tspans[1].fill)
        # Two ranges that differed in a stroke's width alone are one now.
        self.assertEqual([[t.content for t in e["widths-stroke"].tspans] for e in (before, after)], [["a", "b"], ["ab"]])

    def test_a_text_with_an_arrowhead_comes_back_from_two_presses(self):
        # A range has no arrowheads, so its stroke is its element's without them.
        text = _swapped(0)[0]["ranges"]
        text = dataclasses.replace(text, stroke=dataclasses.replace(text.stroke, start_arrow=Arrowhead.CIRCLE, start_arrow_scale=50.0))
        once = swap_paint(text)
        self.assertEqual((once.stroke.start_arrow, once.stroke.start_arrow_scale), (Arrowhead.CIRCLE, 50.0))
        for t in once.tspans:
            if isinstance(t.stroke, Stroke):
                self.assertEqual((t.stroke.start_arrow, t.stroke.start_arrow_scale), (Arrowhead.NONE, 100.0), t.content)
        self.assertEqual(swap_paint(once), text)

    def test_two_presses_give_every_paint_back(self):
        before, after, _ = _swapped(2)
        width_lost = no_solid = same = 0
        for eid, old in before.items():
            old, new = _wears(old), _wears(after[eid])
            if eid not in LEFT_ALONE and eid.endswith("-stroke"):
                # The one thing that is lost: a stroke's width and its like,
                # for there is no stroke without a colour.
                self.assertEqual((new.fill, new.stroke.color, new.stroke.opacity, new.stroke.width),
                                 (None, old.stroke.color, old.stroke.opacity, 1.0), eid)
                width_lost += 1
                continue
            if eid.startswith("grad-") and None in (old.fill, old.stroke):
                self.assertEqual((new.fill_gradient, new.stroke_gradient), (old.fill_gradient, old.stroke_gradient), eid)
                no_solid += 1
                continue
            self.assertEqual(new, old, eid)
            same += 1
        self.assertEqual((width_lost, no_solid), (13, 5))
        self.assertGreater(same, 45)

    def test_one_undo_gives_the_document_back(self):
        before, _, model = _swapped(1)
        self.assertTrue(model.can_undo)
        model.undo()
        self.assertEqual({e.id: e for e in _elements(model.document)}, before)
        self.assertFalse(model.can_undo)

    def test_a_swap_that_changes_nothing_is_no_undo_step(self):
        with open(FIXTURE, encoding="utf-8") as f:
            model = Model(document=svg_to_document(f.read()))
        ctrl = Controller(model=model)
        self.assertFalse(ctrl.swap_selection_paint())
        ids = [e.id for e in model.document.layers[0].children]
        for eid in sorted(LEFT_ALONE | {"rect-none", "text-none"}):
            ctrl.select_element((0, ids.index(eid)))
            self.assertFalse(ctrl.swap_selection_paint(), eid)
        self.assertFalse(model.can_undo)

    def test_a_group_named_with_its_own_member_changes_that_member_once(self):
        # A selection holds no element beside its own ancestor, but
        # doc.set_selection can still write one. Rust and Swift read each
        # element from the document as it was, so the member changes once.
        with open(FIXTURE, encoding="utf-8") as f:
            doc = svg_to_document(f.read())
        group = next(i for i, e in enumerate(doc.layers[0].children) if hasattr(e, "children"))
        whole, member = ElementSelection.all((0, group)), ElementSelection.all((0, group, 0))
        edits = (Controller.swap_selection_paint, lambda c: c.edit_selection_color("invert", True))
        for edit in edits:
            left = []
            for selection in ((whole,), (whole, member), (member, whole)):
                model = Model(document=dataclasses.replace(doc, selection=Selection(selection)))
                self.assertTrue(edit(Controller(model=model)))
                left.append(model.document.layers)
            self.assertNotEqual(left[0], doc.layers)
            self.assertEqual(left[1:], [left[0]] * 2)


if __name__ == "__main__":
    unittest.main()
