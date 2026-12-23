"""Stroke panel WEIGHT sync from selection (decision-5).

The Stroke panel's weight field must show the SELECTED element's
``stroke.width`` (its effective/baked weight after the scale counter-scale
work), not the YAML default. ``sync_stroke_panel_from_selection`` writes the
selected element's stroke width into the ``stroke_width`` global key that the
weight widget reads (stroke.yaml ``init: weight: state.stroke_width``).
"""
from absl.testing import absltest

from workspace_interpreter.effects import sync_stroke_panel_from_selection
from workspace_interpreter.state_store import StateStore
from document.document import Document, ElementSelection
from document.model import Model
from geometry.element import (
    Layer, LineCap, LineJoin, Rect, RgbColor, Stroke, StrokeAlign, Text,
)
from geometry.tspan import Tspan


class StrokePanelSyncTest(absltest.TestCase):

    def _store(self):
        # Register the Stroke panel state so the sync (which no-ops when the
        # panel is absent) writes panel.weight.
        store = StateStore()
        store.init_panel("stroke_panel_content", {"weight": 1.0})
        return store

    def _model(self, *, width=None, selected=True):
        stroke = (Stroke(color=RgbColor(0, 0, 0), width=width)
                  if width is not None else None)
        rect = Rect(x=0, y=0, width=10, height=10, stroke=stroke)
        layer = Layer(children=(rect,), name="L0")
        sel = (frozenset({ElementSelection.all((0, 0))})
               if selected else frozenset())
        return Model(document=Document(layers=(layer,), selection=sel))

    def _weight(self, store):
        return store.get_panel("stroke_panel_content", "weight")

    def test_weight_from_selected_element(self):
        store = self._store()
        # A scaled element baked its stroke to 2.5pt — the panel must show it.
        sync_stroke_panel_from_selection(store, self._model(width=2.5))
        self.assertEqual(self._weight(store), 2.5)

    def test_no_selection_uses_model_default(self):
        store = self._store()
        m = self._model(width=2.5, selected=False)
        sync_stroke_panel_from_selection(store, m)
        self.assertEqual(self._weight(store), m.default_stroke.width)

    def test_selected_element_without_stroke_uses_default(self):
        store = self._store()
        m = self._model(width=None, selected=True)  # rect has no stroke
        sync_stroke_panel_from_selection(store, m)
        self.assertEqual(self._weight(store), m.default_stroke.width)

    def test_noop_when_panel_absent(self):
        store = StateStore()  # no stroke panel registered
        sync_stroke_panel_from_selection(store, self._model(width=2.5))
        self.assertIsNone(store.get_panel("stroke_panel_content", "weight"))

    def test_none_model_does_not_raise(self):
        store = self._store()
        sync_stroke_panel_from_selection(store, None)  # must not raise

    def test_cap_join_from_selected_element(self):
        # The panel reflects the selection's cap / join, not just weight.
        store = StateStore()
        store.init_panel("stroke_panel_content",
                         {"weight": 1.0, "cap": "butt", "join": "miter"})
        stroke = Stroke(color=RgbColor(0, 0, 0), width=1.0,
                        linecap=LineCap.ROUND, linejoin=LineJoin.BEVEL)
        rect = Rect(x=0, y=0, width=10, height=10, stroke=stroke)
        layer = Layer(children=(rect,), name="L0")
        m = Model(document=Document(
            layers=(layer,), selection=frozenset({ElementSelection.all((0, 0))})))
        sync_stroke_panel_from_selection(store, m)
        self.assertEqual(store.get_panel("stroke_panel_content", "cap"), "round")
        self.assertEqual(store.get_panel("stroke_panel_content", "join"), "bevel")

    def test_fields_emptied_by_a_text_of_two_strokes_come_back(self):
        # A text whose ranges differ empties the fields they differ in
        # (TSPAN.md, Row 754). The next selection must not keep them empty:
        # the ports build the panel anew each time, this store lasts. A rect
        # shows its own stroke's (row 766), and nothing selected the panel's.
        store = StateStore({"stroke_miter_limit": 7.0, "stroke_align": "outside",
                            "stroke_dashed": True})
        bound = {"miter_limit": 7.0, "align_stroke": "outside", "dashed": True}
        store.init_panel("stroke_panel_content", {"weight": 1.0, **bound})
        own = Stroke(color=RgbColor(0, 0, 1), width=2.0)
        text = Text(x=0, y=0, content="", font_size=12.0, tspans=(
            Tspan(id=0, content="A"), Tspan(id=1, content="B", stroke=own)),
            stroke=Stroke(color=RgbColor(1, 0, 0), width=6.0, miter_limit=4.0,
                          align=StrokeAlign.INSIDE, dash_pattern=(3.0, 1.0)))
        rect = Rect(x=0, y=0, width=10, height=10,
                    stroke=Stroke(color=RgbColor(0, 0, 0), width=3.0))
        layer = Layer(children=(text, rect), name="L0")

        def show(*paths):
            sync_stroke_panel_from_selection(store, Model(document=Document(
                layers=(layer,),
                selection=frozenset(ElementSelection.all(p) for p in paths))))
            return {k: store.get_panel("stroke_panel_content", k) for k in bound}

        empty = {"miter_limit": None, "align_stroke": "", "dashed": None}
        self.assertEqual(show((0, 0)), empty)
        self.assertEqual(show((0, 1)), {"miter_limit": 10.0, "align_stroke": "center",
                                        "dashed": False})
        self.assertEqual(show((0, 0)), empty)
        self.assertEqual(show(), bound)


if __name__ == "__main__":
    absltest.main()
