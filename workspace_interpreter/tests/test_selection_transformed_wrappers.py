"""Row 879: click, Direct/Group Selection marquees, Magic Wand, and live-copy
marquee resolution over TransformedElem wrappers (reference arm).

Replays `test_fixtures/algorithms/selection_transformed_wrappers.json` on
`test_fixtures/svg/transformed_hidden_locked.svg` and the inline hollow /
live-copy SVGs. Mirrors Rust (`jas_dioxus/src/interpreter/effects.rs`) and
Swift (`JasSwift/Tests/Tools/SelectionTransformedWrappersTests.swift`).
"""

from __future__ import annotations

import dataclasses
import json
import os
import sys

_ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
_JAS_DIR = os.path.join(_ROOT, "jas")
if _JAS_DIR not in sys.path:
    sys.path.insert(0, _JAS_DIR)

from algorithms.magic_wand import MagicWandConfig
from document.controller import Controller
from document.document import ElementSelection
from document.model import Model
from geometry.element import Color, Fill, Rect
from geometry.svg import svg_to_document
from workspace_interpreter import doc_primitives

_FIXTURE = os.path.join(
    _ROOT, "test_fixtures", "algorithms", "selection_transformed_wrappers.json"
)
_SVG_DIR = os.path.join(_ROOT, "test_fixtures", "svg")


def _load_fixture() -> dict:
    with open(_FIXTURE, encoding="utf-8") as f:
        return json.load(f)


def _setup_doc(data: dict):
    svg_path = os.path.join(_SVG_DIR, data["setup_svg"])
    with open(svg_path, encoding="utf-8") as f:
        return svg_to_document(f.read())


def test_click_cases_over_transformed_hidden_locked():
    data = _load_fixture()
    doc = _setup_doc(data)
    with doc_primitives.with_doc(doc):
        for c in data["click_cases"]:
            if c["root"] is not None:
                got = doc_primitives.hit_test(c["x"], c["y"], c["root"])
            elif c["deep"]:
                got = doc_primitives.hit_test_deep(c["x"], c["y"])
            else:
                got = doc_primitives.hit_test(c["x"], c["y"])
            assert got == c["expect"], f"{c['name']}: got {got}, want {c['expect']}"


def test_partial_marquee_cases_over_transformed_hidden_locked():
    data = _load_fixture()
    doc = _setup_doc(data)
    for c in data["partial_marquee_cases"]:
        model = Model(doc)
        Controller(model).partial_select_rect(c["x"], c["y"], c["width"], c["height"])
        got = sorted(
            [
                {
                    "path": list(es.path),
                    "cps": sorted(es.kind.cps) if hasattr(es.kind, "cps") else None,
                }
                for es in model.document.selection
            ],
            key=lambda item: item["path"],
        )
        assert got == c["expect"], f"{c['name']}: got {got}, want {c['expect']}"


def test_a_shift_marquee_toggles_the_points_of_a_wrapper_selected_whole():
    """Its entry becomes the drawn rect's, and whole with some points stays whole
    (SELECTION.md): not a second entry beside it. Another wrapper's entry stays.
    The rect is seen at 150 to 168."""
    doc = _setup_doc(_load_fixture())
    model = Model(dataclasses.replace(
        doc, selection=frozenset({ElementSelection.all((0, 5, 0)), ElementSelection.all((0, 3))})))
    Controller(model).partial_select_rect(148, 82, 4, 18, extend=True)
    assert model.document.selection == {
        ElementSelection.all((0, 3)), ElementSelection.all((0, 5, 0, 0, 0))}


def test_group_marquee_cases_over_transformed_hidden_locked():
    data = _load_fixture()
    doc = _setup_doc(data)
    for c in data["group_marquee_cases"]:
        model = Model(doc)
        Controller(model).interior_select_rect(c["x"], c["y"], c["width"], c["height"])
        got = sorted(list(es.path) for es in model.document.selection)
        assert got == c["expect"], f"{c['name']}: got {got}, want {c['expect']}"


def test_magic_wand_cases_over_transformed_hidden_locked():
    from algorithms.magic_wand import magic_wand_select
    data = _load_fixture()
    base_doc = _setup_doc(data)
    cfg = MagicWandConfig()
    for c in data["magic_wand_cases"]:
        rgb = c["seed_fill"]
        fill = None if rgb is None else Fill(color=Color.rgb(rgb[0] / 255.0, rgb[1] / 255.0, rgb[2] / 255.0))
        seed_rect = Rect(x=200.0, y=10.0, width=16.0, height=16.0, fill=fill, stroke=None)
        layer0 = base_doc.layers[0]
        new_layer0 = dataclasses.replace(layer0, children=layer0.children + (seed_rect,))
        doc = dataclasses.replace(base_doc, layers=(new_layer0,) + base_doc.layers[1:])
        got = [list(p) for p in magic_wand_select(doc, tuple(c["seed_path"]), cfg)]
        assert got == c["expect"], f"{c['name']}: got {got}, want {c['expect']}"


def test_hollow_transformed_click_cases():
    data = _load_fixture()
    doc = svg_to_document(data["hollow_transformed_svg"])
    with doc_primitives.with_doc(doc):
        for c in data["hollow_click_cases"]:
            got = (
                doc_primitives.hit_test_deep(c["x"], c["y"])
                if c["deep"]
                else doc_primitives.hit_test(c["x"], c["y"])
            )
            assert got == c["expect"], f"{c['name']}: got {got}, want {c['expect']}"


def test_live_copy_in_group_and_wrapper_cases():
    data = _load_fixture()
    doc = svg_to_document(data["live_copy_svg"])
    for c in data["live_copy_cases"]:
        kind = c["kind"]
        if kind == "select_rect":
            model = Model(doc)
            Controller(model).select_rect(c["x"], c["y"], c["width"], c["height"])
            got = sorted(list(es.path) for es in model.document.selection)
        elif kind == "select_polygon":
            model = Model(doc)
            Controller(model).select_polygon([(p[0], p[1]) for p in c["polygon"]])
            got = sorted(list(es.path) for es in model.document.selection)
        elif kind == "hit_test":
            with doc_primitives.with_doc(doc):
                got = (
                    doc_primitives.hit_test_deep(c["x"], c["y"])
                    if c["deep"]
                    else doc_primitives.hit_test(c["x"], c["y"])
                )
        else:
            raise AssertionError(f"unknown kind {kind}")
        assert got == c["expect"], f"{c['name']}: got {got}, want {c['expect']}"


def test_scale_strokes_off_click_and_wand_wrapper_attrs():
    from algorithms.magic_wand import magic_wand_select
    from geometry.element import Stroke, Transform, TransformedElem
    from geometry.transformed import map_element_geometry

    data = _load_fixture()
    click_doc = svg_to_document(data["scale_strokes_off_click_svg"])
    with doc_primitives.with_doc(click_doc):
        for c in data["scale_strokes_off_click_cases"]:
            got = (
                doc_primitives.hit_test_deep(c["x"], c["y"])
                if c["deep"]
                else doc_primitives.hit_test(c["x"], c["y"])
            )
            assert got == c["expect"], f"{c['name']}: got {got}, want {c['expect']}"

    wand_doc = svg_to_document(data["wand_wrapper_attrs_svg"])
    for c in data["wand_wrapper_attrs_cases"]:
        cfg = MagicWandConfig(blending_mode=bool(c["blending_mode"]))
        got = [list(p) for p in magic_wand_select(wand_doc, tuple(c["seed_path"]), cfg)]
        assert got == c["expect"], f"{c['name']}: got {got}, want {c['expect']}"

    inner = TransformedElem(
        child=Rect(x=10.0, y=10.0, width=10.0, height=10.0,
                   fill=Fill(color=Color.rgb(1.0, 0.0, 0.0)),
                   stroke=Stroke(color=Color.rgb(0.0, 0.0, 0.0), width=2.0)),
        matrix=Transform(a=2.0, d=2.0),
        scale_strokes=True,
        locked=True,
    )
    assert map_element_geometry(inner, Transform(a=2.0, d=2.0)).locked is True
    unlocked_outer = TransformedElem(
        child=Rect(x=10.0, y=10.0, width=10.0, height=10.0,
                   fill=Fill(color=Color.rgb(1.0, 0.0, 0.0)), locked=True),
        matrix=Transform(a=2.0, d=2.0),
        scale_strokes=True,
        locked=False,
    )
    assert map_element_geometry(unlocked_outer, Transform(a=2.0, d=2.0)).locked is True
    assert magic_wand_select(wand_doc, (99, 99), MagicWandConfig()) == []


def test_row887_live_children_singular_cycles_and_skewed_marquees():
    data = _load_fixture()
    doc = svg_to_document(data["row887_live_wrappers_svg"])
    for c in data["row887_live_wrappers_cases"]:
        kind = c["kind"]
        if kind == "hit_test":
            with doc_primitives.with_doc(doc):
                got = (
                    doc_primitives.hit_test_deep(c["x"], c["y"])
                    if c["deep"]
                    else doc_primitives.hit_test(c["x"], c["y"])
                )
        elif kind == "select_rect":
            model = Model(doc)
            Controller(model).select_rect(c["x"], c["y"], c["width"], c["height"])
            got = sorted(list(es.path) for es in model.document.selection)
        elif kind == "select_polygon":
            model = Model(doc)
            Controller(model).select_polygon([(p[0], p[1]) for p in c["polygon"]])
            got = sorted(list(es.path) for es in model.document.selection)
        elif kind == "interior_select_rect":
            model = Model(doc)
            Controller(model).interior_select_rect(c["x"], c["y"], c["width"], c["height"])
            got = sorted(list(es.path) for es in model.document.selection)
        elif kind == "partial_select_rect":
            model = Model(doc)
            Controller(model).partial_select_rect(c["x"], c["y"], c["width"], c["height"])
            got = sorted(
                [
                    {
                        "path": list(es.path),
                        "cps": sorted(es.kind.cps) if hasattr(es.kind, "cps") else None,
                    }
                    for es in model.document.selection
                ],
                key=lambda item: item["path"],
            )
        else:
            raise AssertionError(f"unknown kind {kind}")
        assert got == c["expect"], f"{c['name']}: got {got}, want {c['expect']}"


def test_row885_magic_wand_click_in_group_seeds_clicked_leaf():
    from algorithms.magic_wand import magic_wand_select
    from document.document import ElementSelection
    from workspace_interpreter.effects import _eval, run_effects
    from workspace_interpreter.state_store import StateStore

    data = _load_fixture()
    doc = svg_to_document(data["wand_group_click_svg"])
    ws_path = os.path.join(_ROOT, "workspace", "workspace.json")
    with open(ws_path, encoding="utf-8") as f:
        ws = json.load(f)
    on_mousedown = ws["tools"]["magic_wand"]["handlers"]["on_mousedown"]

    for c in data["wand_group_click_cases"]:
        model = Model(doc)
        if c["initial_selection"]:
            Controller(model).set_selection(
                [ElementSelection.all(tuple(p)) for p in c["initial_selection"]]
            )
        store = StateStore()
        all_off = bool(c["all_criteria_off"])
        store.set("magic_wand_fill_color", not all_off)
        store.set("magic_wand_fill_tolerance", 32.0)
        store.set("magic_wand_stroke_color", not all_off)
        store.set("magic_wand_stroke_tolerance", 32.0)
        store.set("magic_wand_stroke_weight", not all_off)
        store.set("magic_wand_stroke_weight_tolerance", 5.0)
        store.set("magic_wand_opacity", not all_off)
        store.set("magic_wand_opacity_tolerance", 5.0)
        store.set("magic_wand_blending_mode", False)

        def _wand_apply(spec, ctx, st, _model=model):
            seed = _eval(spec["seed"], st, ctx)
            mode = _eval(spec["mode"], st, ctx)
            cfg = MagicWandConfig(
                fill_color=bool(st.get("magic_wand_fill_color")),
                fill_tolerance=float(st.get("magic_wand_fill_tolerance")),
                stroke_color=bool(st.get("magic_wand_stroke_color")),
                stroke_tolerance=float(st.get("magic_wand_stroke_tolerance")),
                stroke_weight=bool(st.get("magic_wand_stroke_weight")),
                stroke_weight_tolerance=float(st.get("magic_wand_stroke_weight_tolerance")),
                opacity=bool(st.get("magic_wand_opacity")),
                opacity_tolerance=float(st.get("magic_wand_opacity_tolerance")),
                blending_mode=bool(st.get("magic_wand_blending_mode")),
            )
            matches = magic_wand_select(_model.document, tuple(seed), cfg)
            new_set = [ElementSelection.all(p) for p in matches]
            if mode == "add":
                existing = list(_model.document.selection)
                have = {es.path for es in existing}
                for es in new_set:
                    if es.path not in have:
                        existing.append(es)
                        have.add(es.path)
                Controller(_model).set_selection(existing)
            elif mode == "subtract":
                drop = {es.path for es in new_set}
                kept = [es for es in _model.document.selection if es.path not in drop]
                Controller(_model).set_selection(kept)
            else:
                Controller(_model).set_selection(new_set)

        def _clear_sel(_spec, _ctx, _st, _model=model):
            Controller(_model).set_selection([])

        ctx = {
            "event": {
                "doc_x": float(c["x"]),
                "doc_y": float(c["y"]),
                "modifiers": {
                    "shift": bool(c["shift"]),
                    "alt": bool(c["alt"]),
                },
            }
        }
        with doc_primitives.with_doc(model.document):
            run_effects(
                on_mousedown,
                ctx,
                store,
                platform_effects={
                    "doc.magic_wand.apply": _wand_apply,
                    "doc.clear_selection": _clear_sel,
                },
            )
        got = sorted(list(es.path) for es in model.document.selection)
        assert got == c["expect"], f"{c['name']}: got {got}, want {c['expect']}"
