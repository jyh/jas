"""The Stroke panel shows the selected element's miter limit, alignment and
dash family, and an edit of one dash field keeps the others as shown. The
cases are shared: ``test_fixtures/stroke_apply/panel_display.json``."""

import dataclasses
import json
import os
import sys

import pytest

_ROOT = os.path.join(os.path.dirname(__file__), "..", "..")
sys.path.insert(0, os.path.join(_ROOT, "jas"))

from document.document import Document, ElementSelection, Selection  # noqa: E402
from document.model import Model  # noqa: E402
from geometry.element import (  # noqa: E402
    ArrowAlign, Arrowhead, Color, Group, Layer, LineCap, LineJoin, LineTo, MoveTo, Rect, Stroke, StrokeAlign, Text,
    TextPath,
)
from geometry.tspan import TSPAN_STROKE_NONE, Tspan  # noqa: E402

from workspace_interpreter.effects import (  # noqa: E402
    apply_stroke_panel_to_selection,
    sync_stroke_panel_from_selection,
)
from workspace_interpreter.state_store import StateStore  # noqa: E402

PANEL = "stroke_panel_content"
GLOBAL = {"align_stroke": "stroke_align", "weight": "stroke_width"}
LENGTHS = ("dash_1", "gap_1", "dash_2", "gap_2", "dash_3", "gap_3")

with open(os.path.join(_ROOT, "test_fixtures", "stroke_apply", "panel_display.json"),
          encoding="utf-8") as f:
    CORPUS = json.load(f)


def _and_on_a_path(rows):
    """Each row, and each with a text once more with the text along a path."""
    said = [(c, json.dumps(c)) for c in rows]
    return [*rows, *({**json.loads(s.replace('"text":', '"on_path":')), "name": c["name"] + "_on_a_path"}
                     for c, s in said if '"text":' in s)]


#: Selected before each mixed selection, and what a text wears that none of its
#: letters does: nothing of it may be shown.
BEFORE = {"miter_limit": 3.0, "align": "inside", "dash": [9.0, 8.0, 7.0, 6.0],
          "dash_align_anchors": True, "cap": "round", "join": "bevel", "width": 9.0}
#: Selected before each mixed selection too: they blank or fill every field.
FIRST = ({**BEFORE, "arrows": "simple_arrow"}, {"text": [{}, {"none": True}]})


def _stroke(spec):
    known = {"miter_limit", "align", "dash", "dash_align_anchors", "cap", "join", "arrows", "none", "width",
             "start_arrow", "end_arrow", "start_scale", "end_scale", "arrow_align"}
    assert set(spec) <= known, spec
    if spec.get("none"):
        return None
    both, scale = spec.get("arrows", "none"), 50.0 if "arrows" in spec else 100.0
    return Stroke(
        linecap=LineCap(spec.get("cap", "butt")), linejoin=LineJoin(spec.get("join", "miter")),
        start_arrow=Arrowhead(spec.get("start_arrow", both)), end_arrow=Arrowhead(spec.get("end_arrow", both)),
        start_arrow_scale=spec.get("start_scale", scale), end_arrow_scale=spec.get("end_scale", scale),
        arrow_align=ArrowAlign(spec.get("arrow_align", "tip_at_end")),
        color=Color.from_hex("#ff0000"), width=spec.get("width", 2.0),
        miter_limit=spec.get("miter_limit", 10.0),
        align=StrokeAlign(spec.get("align", "center")),
        dash_pattern=tuple(spec.get("dash", ())),
        dash_align_anchors=spec.get("dash_align_anchors", False))


def _element(spec):
    """An entry of `strokes`: a rect, a text of a letter a stroke, or a group."""
    if "group" in spec:
        return Group(children=tuple(_element(s) for s in spec["group"]))
    letters = spec.get("text", spec.get("on_path"))
    if letters is not None:
        spans = tuple(
            Tspan(id=i, content="" if s.get("empty") else "A",
                  stroke=_stroke({k: v for k, v in s.items() if k != "empty"}) or TSPAN_STROKE_NONE)
            for i, s in enumerate(letters))
        worn = {"content": "".join(t.content for t in spans), "stroke": _stroke(spec.get("wears", BEFORE)), "tspans": spans}
        return Text(x=0, y=0, **worn) if "text" in spec else TextPath(d=(MoveTo(0, 0), LineTo(90, 0)), **worn)
    return Rect(x=0, y=0, width=9, height=9, stroke=_stroke(spec))


def _model(*elements, selected=0):
    rects = tuple(Rect(x=0, y=0, width=9, height=9, stroke=e) if isinstance(e, Stroke) else e
                  for e in elements)
    model = Model()
    model.default_stroke = _stroke({})  # as wide as the panel's own weight
    model._document = Document(
        layers=(Layer(children=rects),),
        selection=frozenset() if selected is None
        else frozenset({ElementSelection.all((0, selected))}))
    return model


def _store(own=None):
    store = StateStore()
    own = {**CORPUS["own"], **(own or {})}
    store.init_panel(PANEL, dict(own))
    for field, value in own.items():
        store.set(GLOBAL.get(field, "stroke_" + field), value)
    return store


def _shown(store):
    return {field: store.get_panel(PANEL, field) for field in CORPUS["own"]}


def test_the_corpus_is_whole():
    assert len(CORPUS["cases"]) >= 12 and len(CORPUS["edits"]) >= 7
    assert len(CORPUS["typed"]) >= 10 and len(CORPUS["mixed"]) >= 35
    assert len(CORPUS["defaults"]) >= 26


@pytest.mark.parametrize("case", CORPUS["cases"], ids=lambda c: c["name"])
def test_the_panel_shows_the_selections_stroke(case):
    store = _store()
    sync_stroke_panel_from_selection(store, _model(_stroke(case["stroke"])))
    assert _shown(store) == {**CORPUS["own"], **case["shows"]}


@pytest.mark.parametrize("case", CORPUS["cases"], ids=lambda c: c["name"])
def test_nothing_of_one_element_stays_for_the_next(case):
    store = _store()
    strokes = (_stroke(case["stroke"]), _stroke({}))
    sync_stroke_panel_from_selection(store, _model(*strokes))
    sync_stroke_panel_from_selection(store, _model(*strokes, selected=1))
    assert _shown(store) == CORPUS["own"]
    sync_stroke_panel_from_selection(store, _model(*strokes))
    sync_stroke_panel_from_selection(store, _model(*strokes, selected=None))
    assert _shown(store) == CORPUS["own"]


@pytest.mark.parametrize("edit", CORPUS["edits"], ids=lambda c: c["name"])
def test_an_edit_of_one_dash_field_keeps_the_others(edit):
    from document.controller import Controller

    store, model = _store(), _model(_stroke(edit["stroke"]))
    sync_stroke_panel_from_selection(store, model)
    field, value = edit["commit"]
    store.set_panel(PANEL, field, value)
    apply_stroke_panel_to_selection(store, Controller(model), field)
    got = model.document.get_element((0, 0)).stroke
    assert list(got.dash_pattern) == edit["dash"]
    assert got.dash_align_anchors is edit["dash_align_anchors"]


@pytest.mark.parametrize("case", _and_on_a_path(CORPUS["typed"]), ids=lambda c: c["name"])
@pytest.mark.parametrize("wired", [False, True], ids=["called", "subscribed"])
def test_edits_one_after_another(case, wired):
    """Each commit is the two-way write of a widget: the panel's field, then
    its global. The apply is called once, or runs by its subscription."""
    from document.controller import Controller
    from workspace_interpreter.effects import subscribe_stroke_panel

    at, store = 0, _store(case["own"])
    model = _model(*(_element(s) for s in case["strokes"]))
    if wired:
        subscribe_stroke_panel(store, lambda: Controller(model))
    sync_stroke_panel_from_selection(store, model)
    for step in case["steps"]:
        if "select" in step:
            at = step["select"]
            model._document = dataclasses.replace(
                model.document, selection=frozenset({ElementSelection.all((0, at))}))
        else:
            field, value = step["commit"]
            store.set_panel(PANEL, field, value)
            store.set(GLOBAL.get(field, "stroke_" + field), value)
            if not wired:
                apply_stroke_panel_to_selection(store, Controller(model), field)
        sync_stroke_panel_from_selection(store, model)
        if "commit" in step:
            shown = _shown(store)
            after = _strokes_of(model.document.get_element((0, at)))
            assert [[list(s.dash_pattern) for s in after], [shown[f] for f in LENGTHS]] == [
                [step["dash"]] * len(after), step["lengths"]], step


def test_a_write_to_the_global_alone_stays_as_written():
    """A write to a global that leaves the panel's field alone: the apply after
    it must not put the panel's lengths back over it."""
    from document.controller import Controller

    store, model = _store(), _model(_stroke({"dash": [3.0, 1.0]}))
    sync_stroke_panel_from_selection(store, model)
    for field, value in (("stroke_dash_1", 9.0), ("stroke_gap_1", 8.0)):
        store.set(field, value)
        apply_stroke_panel_to_selection(store, Controller(model), field)
    assert (store.get("stroke_dash_1"), store.get("stroke_gap_1")) == (9.0, 8.0)


def test_a_field_given_the_value_its_global_holds_reaches_the_selection():
    """The panel shows the element's cap and weight, so the person can commit
    the value the global has had all along."""
    from document.controller import Controller
    from workspace_interpreter.effects import subscribe_stroke_panel

    store, model = _store(), _model(_stroke({"cap": "round"}))
    store.set("stroke_width", 7.0)
    heard = []
    store.subscribe(["stroke_cap"], lambda *a: heard.append(a))
    subscribe_stroke_panel(store, lambda: Controller(model))
    sync_stroke_panel_from_selection(store, model)
    for field, value in (("cap", "butt"), ("weight", 7.0)):
        store.set_panel(PANEL, field, value)
        store.set(GLOBAL.get(field, "stroke_" + field), value)
    got = model.document.get_element((0, 0)).stroke
    assert (got.linecap, got.width) == (LineCap.BUTT, 7.0)
    assert heard == [], "a subscriber that asks for changes hears none"


def test_a_dash_edit_beside_a_blank_box_leaves_the_box_unticked():
    """The apps' rule: a blank box starts an edit as an unticked one does, and
    nothing of the text stays in the panel after it."""
    from document.controller import Controller

    store = _store()
    model = _model(_element({"text": [{"dash": [3.0, 1.0]}, {}]}), _stroke({"dash": [5.0, 2.0]}))
    sync_stroke_panel_from_selection(store, model)
    assert store.get_panel(PANEL, "dashed") is None
    store.set_panel(PANEL, "gap_1", 4.0)
    store.set("stroke_gap_1", 4.0)
    apply_stroke_panel_to_selection(store, Controller(model), "gap_1")
    assert store.get("stroke_dashed") is False
    for at in (1, None):
        model._document = dataclasses.replace(model.document, selection=frozenset(
            () if at is None else {ElementSelection.all((0, at))}))
        sync_stroke_panel_from_selection(store, model)
    assert store.get_panel(PANEL, "dashed") is False


def test_a_panel_whose_globals_nothing_wrote_shows_no_blank_after_a_text():
    store = StateStore()
    held = {**CORPUS["own"], "cap": "square", "weight": 3.0}
    store.init_panel(PANEL, dict(held))
    model = _model(_element(FIRST[1]), selected=None)
    model.default_stroke = None
    sync_stroke_panel_from_selection(store, model)
    assert _shown(store) == held
    doc = model.document
    model._document = dataclasses.replace(doc, selection=frozenset({ElementSelection.all((0, 0))}))
    sync_stroke_panel_from_selection(store, model)
    assert store.get_panel(PANEL, "cap") == ""
    model._document = doc
    sync_stroke_panel_from_selection(store, model)
    assert _shown(store) == {**CORPUS["own"], "weight": 1.0}


@pytest.mark.parametrize("case", _and_on_a_path(CORPUS["mixed"]), ids=lambda c: c["name"])
def test_a_selection_of_several_strokes(case):
    from document.controller import Controller

    store, count = _store(case["own"]), len(case["strokes"])
    model = _model(*map(_element, [*case["strokes"], *FIRST]), selected=None)
    model.default_stroke = None if case.get("no_default") else _stroke(case.get("default", {}))
    doc = model.document
    for picked in ([count], [count + 1], case.get("order", range(count))):
        model._document = dataclasses.replace(doc, selection=Selection(
            ElementSelection.all((0, i)) for i in picked))
        sync_stroke_panel_from_selection(store, model)
    assert _shown(store) == {**CORPUS["own"], **case["own"], **case["shows"]}
    field, value = case["commit"]
    before = _all_strokes(model, count)
    store.set_panel(PANEL, field, value)
    store.set(GLOBAL.get(field, "stroke_" + field), value)
    apply_stroke_panel_to_selection(store, Controller(model), field)
    got = _all_strokes(model, count)
    assert [s and list(s.dash_pattern) for s in got] == case["dashes"]
    assert [s and s.dash_align_anchors for s in got] == case["anchors"]
    if "widths" in case:
        assert [s and s.width for s in got] == case["widths"]
    model.undo()
    assert _all_strokes(model, count) == before, "one undo gives every stroke back"
    model.redo()
    assert _all_strokes(model, count) == got
    model._document = dataclasses.replace(model.document, selection=frozenset())
    sync_stroke_panel_from_selection(store, model)
    assert _shown(store) == {**CORPUS["own"], **case["own"], **case["then"]}
    if not case.get("no_default"):  # there the edit made the default of the stroke it built on
        assert {f: store.get(GLOBAL.get(f, "stroke_" + f)) for f in CORPUS["own"]} == _shown(store)


@pytest.mark.parametrize("case", _and_on_a_path(CORPUS["defaults"]), ids=lambda c: c["name"])
def test_with_no_stroke_to_show_the_panel_shows_the_default(case):
    """The default stroke is the one the next line takes. An edit, and a press
    that reads the panel, start from what is shown."""
    from document.controller import Controller
    from document.op_apply import op_apply
    from workspace_interpreter.effects import run_effects, subscribe_stroke_panel
    from workspace_interpreter.loader import load_workspace

    own, count = {**CORPUS["own"], **case["own"]}, len(case["strokes"])
    store = _store(case["own"])
    model = _model(*map(_element, case["strokes"]), selected=None)
    model.default_stroke = None if case["default"] is None else _stroke(case["default"])
    subscribe_stroke_panel(store, lambda: Controller(model))
    store.set_panel(PANEL, "cap", "square")  # shown before: nothing of it stays
    model._document = dataclasses.replace(model.document, selection=Selection(
        ElementSelection.all((0, i)) for i in case["select"]))
    sync_stroke_panel_from_selection(store, model)
    assert _shown(store) == {**own, **case["shows"]}
    if "after" not in case:
        return
    before = _all_strokes(model, count)
    if "press" in case:
        assert case["press"] == "stk_swap_arrowheads"
        actions = load_workspace(os.path.join(_ROOT, "workspace"))["actions"]
        store.set_active_panel(PANEL)
        store.apply_op = lambda op: op_apply(model, op)  # this model is the document
        run_effects(actions["swap_arrowheads"]["effects"],
                    {"active_document": {"has_selection": bool(case["select"])}}, store, model=model,
                    action_name="swap_arrowheads")
    else:
        field, value = case["commit"]
        store.set_panel(PANEL, field, value)
        store.set(GLOBAL.get(field, "stroke_" + field), value)
    assert _all_strokes(model, count) == [_stroke(s) for s in case["after"]]
    assert model.default_stroke == _stroke(case["default_after"])
    got, shown = _all_strokes(model, count), {**CORPUS["own"], **case["then"]}
    sync_stroke_panel_from_selection(store, model)
    assert _shown(store) == shown
    if got != before:
        model.undo()
        assert _all_strokes(model, count) == before, "one undo gives every stroke back"
        model.redo()
    model._document = dataclasses.replace(model.document, selection=frozenset())
    sync_stroke_panel_from_selection(store, model)
    assert _shown(store) == {**CORPUS["own"], **case.get("cleared", case["then"])}
    if "cleared" in case:
        return  # nothing was written for the next line
    for f in case.get("commit", ["start_arrowhead", "end_arrowhead"])[:2]:
        if f in shown:
            assert store.get(GLOBAL.get(f, "stroke_" + f)) == shown[f], f


def _all_strokes(model, count):
    return [s for i in range(count) for s in _strokes_of(model.document.get_element((0, i)))]


def _strokes_of(elem):
    """An element's stroke, or its ranges' effective ones, one for a letter."""
    if isinstance(elem, Group):
        return [s for child in elem.children for s in _strokes_of(child)]
    if not isinstance(elem, (Text, TextPath)):
        return [elem.stroke]
    return [t.effective_stroke(elem.stroke) for t in elem.tspans for _ in t.content]


def _find_widget(node, wid):
    if isinstance(node, dict):
        if node.get("id") == wid:
            return node
        node = list(node.values())
    if isinstance(node, list):
        for child in node:
            hit = _find_widget(child, wid)
            if hit is not None:
                return hit
    return None


def _bare_arrowhead_store() -> StateStore:
    store = StateStore({"stroke_start_arrowhead": "simple_arrow", "stroke_end_arrowhead": "none",
                        "stroke_start_arrowhead_scale": 100.0, "stroke_end_arrowhead_scale": 150.0})
    store.init_panel("stroke", {"start_arrowhead": "simple_arrow", "end_arrowhead": "none",
                                "start_arrowhead_scale": 100.0, "end_arrowhead_scale": 150.0})
    store.set_active_panel("stroke")
    return store


def _arrowhead_fields(store: StateStore) -> tuple:
    return tuple(store.get_panel("stroke", k) for k in
                 ("start_arrowhead", "end_arrowhead", "start_arrowhead_scale", "end_arrowhead_scale"))


def test_the_real_swap_arrowheads_widget_swaps_panel_and_globals():
    import yaml
    from workspace_interpreter.effects import run_effects

    with open(os.path.join(_ROOT, "workspace", "panels", "stroke.yaml"), encoding="utf-8") as f:
        stroke_yaml = yaml.safe_load(f)
    with open(os.path.join(_ROOT, "workspace", "actions.yaml"), encoding="utf-8") as f:
        actions_yaml = yaml.safe_load(f)
    widget = _find_widget(stroke_yaml, "stk_swap_arrowheads")
    behavior = widget["behavior"][0]
    effects = (actions_yaml["actions"][behavior["action"]]["effects"]
               if "action" in behavior else behavior["effects"])
    store = _bare_arrowhead_store()
    run_effects(effects, {}, store)
    assert _arrowhead_fields(store) == ("none", "simple_arrow", 150.0, 100.0)
    assert store.get("stroke_start_arrowhead") == "none"
    assert store.get("stroke_end_arrowhead_scale") == 100.0


def test_the_real_swap_arrowheads_action_does_the_same():
    import yaml
    from workspace_interpreter.effects import run_effects

    with open(os.path.join(_ROOT, "workspace", "actions.yaml"), encoding="utf-8") as f:
        action = yaml.safe_load(f)["actions"]["swap_arrowheads"]
    store = _bare_arrowhead_store()
    run_effects(action["effects"], {}, store)
    assert _arrowhead_fields(store) == ("none", "simple_arrow", 150.0, 100.0)
    assert store.get("stroke_start_arrowhead") == "none"
