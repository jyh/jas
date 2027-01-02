"""Phase 3 of PYTHON_TOOL_RUNTIME.md — doc-aware primitives +
buffers + math primitives."""

from __future__ import annotations

import os
import sys

_JAS_DIR = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", "jas"))
if _JAS_DIR not in sys.path:
    sys.path.insert(0, _JAS_DIR)

import pytest

from workspace_interpreter import anchor_buffers, doc_primitives, point_buffers
from workspace_interpreter.expr import evaluate
from workspace_interpreter.expr_types import Value, ValueType


# ── Math primitives ──────────────────────────────────────


class TestMath:
    def test_min_max_abs(self):
        assert evaluate("min(3, 1, 2)", {}).value == 1.0
        assert evaluate("max(3, 1, 2)", {}).value == 3.0
        assert evaluate("abs(-5)", {}).value == 5.0

    def test_sqrt_and_hypot(self):
        assert evaluate("sqrt(9)", {}).value == 3.0
        assert evaluate("hypot(3, 4)", {}).value == 5.0

    def test_sqrt_rejects_negative(self):
        assert evaluate("sqrt(-1)", {}).type == ValueType.NULL


# ── Doc primitives ───────────────────────────────────────


# The hit test hits PAINTED geometry (SELECTION_TOOL.md § Hit test:
# painted geometry), so a rect these cases hit inside carries a fill.
def _paint():
    from geometry.element import Color, Fill
    return Fill(color=Color.BLACK)


def _doc_with_rect():
    from document.document import Document
    from geometry.element import Layer, Rect as RectElem
    layer = Layer(name="L", children=(
        RectElem(x=10.0, y=10.0, width=20.0, height=20.0, fill=_paint()),
    ))
    return Document(layers=(layer,))


def _doc_two_overlapping_layers():
    """Two layers whose contents both contain (15, 15).

    Layer index 1 is the TOPMOST layer (later in document order paints
    last), so a hit-test at that point must resolve into it. Pins D4 of
    SCOPE-effective-locked.md §3: this reference walks layers reversed,
    and Rust did not, so on any document whose layers overlap the two
    ports disagreed about which element is under the cursor.
    """
    from document.document import Document
    from geometry.element import Layer, Rect as RectElem
    bottom = Layer(name="Background", children=(
        RectElem(x=0.0, y=0.0, width=40.0, height=40.0, fill=_paint()),
    ))
    top = Layer(name="Foreground", children=(
        RectElem(x=10.0, y=10.0, width=20.0, height=20.0, fill=_paint()),
    ))
    return Document(layers=(bottom, top))


class TestDocPrimitives:
    def teardown_method(self, method):
        # Ensure the current-doc slot is reset between tests to
        # avoid order-dependency on the module-local ref.
        doc_primitives._current = None

    def test_hit_test_without_doc_returns_null(self):
        doc_primitives._current = None
        v = evaluate("hit_test(15, 15)", {})
        assert v.type == ValueType.NULL

    def test_hit_test_hits_inside(self):
        with doc_primitives.with_doc(_doc_with_rect()):
            v = evaluate("hit_test(15, 15)", {})
            assert v.type == ValueType.PATH
            assert tuple(v.value) == (0, 0)

    def test_hit_test_prefers_the_topmost_layer(self):
        with doc_primitives.with_doc(_doc_two_overlapping_layers()):
            v = evaluate("hit_test(15, 15)", {})
            assert v.type == ValueType.PATH
            assert tuple(v.value) == (1, 0)

    def test_hit_test_deep_prefers_the_topmost_layer(self):
        with doc_primitives.with_doc(_doc_two_overlapping_layers()):
            v = evaluate("hit_test_deep(15, 15)", {})
            assert v.type == ValueType.PATH
            assert tuple(v.value) == (1, 0)

    def test_hit_test_deep_include_locked_and_hidden(self):
        from geometry.element import Color, Fill, Group, Layer, Rect, Transform, TransformedElem, Visibility
        from document.document import Document

        red = Fill(color=Color.from_hex("#ff0000"))
        blue = Fill(color=Color.from_hex("#0000ff"))
        doc = Document(layers=(
            Layer(name="L1", children=(
                Rect(x=0, y=0, width=20, height=20, fill=blue),
                Rect(x=0, y=0, width=20, height=20, fill=red, locked=True),
                Group(children=(Rect(x=30, y=0, width=20, height=20, fill=red),), locked=True),
                Rect(x=60, y=0, width=20, height=20, fill=red, visibility=Visibility.INVISIBLE),
                Group(children=(Rect(x=90, y=0, width=20, height=20, fill=red, locked=True),),
                      visibility=Visibility.INVISIBLE),
                TransformedElem(
                    child=Rect(x=60, y=20, width=10, height=10, fill=red, locked=True),
                    matrix=Transform.scale(2.0, 2.0),
                    scale_strokes=True,
                    locked=True,
                ),
            )),
            Layer(name="L2", locked=True, children=(
                Rect(x=120, y=0, width=20, height=20, fill=red),
            )),
        ))
        with doc_primitives.with_doc(doc):
            # Default / false / null skip locked (hitting blue behind locked red).
            assert tuple(evaluate("hit_test_deep(10, 10)", {}).value) == (0, 0)
            assert tuple(evaluate("hit_test_deep(10, 10, false)", {}).value) == (0, 0)
            assert tuple(evaluate("hit_test_deep(10, 10, null)", {}).value) == (0, 0)
            # true hits locked self, locked group member, locked layer member, locked wrapper.
            assert tuple(evaluate("hit_test_deep(10, 10, true)", {}).value) == (0, 1)
            assert tuple(evaluate("hit_test_deep(40, 10, true)", {}).value) == (0, 2, 0)
            assert tuple(evaluate("hit_test_deep(130, 10, true)", {}).value) == (1, 0)
            assert tuple(evaluate("hit_test_deep(130, 50, true)", {}).value) == (0, 5)
            assert evaluate("hit_test_deep(130, 50)", {}).type == ValueType.NULL
            # Hidden shape and hidden container stay excluded even with true.
            assert evaluate("hit_test_deep(70, 10, true)", {}).type == ValueType.NULL
            assert evaluate("hit_test_deep(100, 10, true)", {}).type == ValueType.NULL
            # Wrong 3rd-arg types or wrong arity return null.
            for bad in ("1", "'true'", "#ff0000"):
                assert evaluate(f"hit_test_deep(10, 10, {bad})", {}).type == ValueType.NULL
            assert evaluate("hit_test_deep(10, 10, true, false)", {}).type == ValueType.NULL

    def test_hit_test_deep_include_locked_transformed_kept_stroke_child(self):
        """Order 370 (c) / row 896: TransformedElem(scale_strokes=False) with
        a locked child is hit only when include_locked=true; a hidden child
        stays excluded."""
        from geometry.element import Color, Fill, Layer, Rect, Transform, TransformedElem, Visibility
        from document.document import Document

        red = Fill(color=Color.from_hex("#ff0000"))
        locked_wrapped = TransformedElem(
            child=Rect(x=10, y=10, width=20, height=20, fill=red, locked=True),
            matrix=Transform.scale(2.0, 2.0),
            scale_strokes=False,
        )
        hidden_wrapped = TransformedElem(
            child=Rect(x=50, y=10, width=20, height=20, fill=red, locked=True, visibility=Visibility.INVISIBLE),
            matrix=Transform.scale(2.0, 2.0),
            scale_strokes=False,
        )
        doc = Document(layers=(Layer(name="L1", children=(locked_wrapped, hidden_wrapped)),))
        with doc_primitives.with_doc(doc):
            assert evaluate("hit_test_deep(40, 40)", {}).type == ValueType.NULL
            assert evaluate("hit_test_deep(40, 40, false)", {}).type == ValueType.NULL
            assert evaluate("hit_test_deep(40, 40, null)", {}).type == ValueType.NULL
            assert tuple(evaluate("hit_test_deep(40, 40, true)", {}).value) == (0, 0)
            assert evaluate("hit_test_deep(120, 40, true)", {}).type == ValueType.NULL

    def test_eyedropper_locked_and_hidden_shared_gesture(self):
        import json, os
        from dataclasses import replace
        from document.controller import Controller
        from document.document import ElementSelection
        from document.model import Model
        from geometry.test_json import document_to_test_json, test_json_to_document
        from tools.tool import ToolContext
        from tools.yaml_tool import YamlTool

        root = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
        ws = json.load(open(os.path.join(root, "workspace", "workspace.json"), encoding="utf-8"))
        cases = json.load(open(
            os.path.join(root, "test_fixtures", "gestures", "eyedropper_locked_and_hidden.json"),
            encoding="utf-8",
        ))
        assert len(cases) == 5
        for tc in cases:
            setup_text = open(
                os.path.join(root, "test_fixtures", "expected", tc["setup_test_json"]),
                encoding="utf-8",
            ).read()
            doc = test_json_to_document(setup_text)
            if tc.get("selection"):
                doc = replace(doc, selection=frozenset(
                    ElementSelection.all(tuple(p)) for p in tc["selection"]
                ))
            model = Model(document=doc)
            ctrl = Controller(model=model)
            ctx = ToolContext(
                model=model,
                controller=ctrl,
                hit_test_selection=lambda x, y: False,
                hit_test_handle=lambda x, y: None,
                hit_test_text=lambda x, y: None,
                hit_test_path_curve=lambda x, y: None,
                request_update=lambda: None,
            )
            tool = YamlTool.from_workspace_tool(ws["tools"][tc["tool"]])
            tool.activate(ctx)
            for ev in tc["events"]:
                x, y = float(ev["x"]), float(ev["y"])
                shift = bool(ev.get("shift", False))
                alt = bool(ev.get("alt", False))
                if ev["kind"] == "press":
                    tool.on_press(ctx, x, y, shift, alt)
                elif ev["kind"] == "release":
                    tool.on_release(ctx, x, y, shift, alt)
            expected = open(
                os.path.join(root, "test_fixtures", "gestures", tc["expected_json"]),
                encoding="utf-8",
            ).read()
            assert document_to_test_json(model.document) == expected, tc["name"]
            assert model.can_undo is tc["expected_can_undo"], tc["name"]

    def test_hit_test_misses_outside(self):
        with doc_primitives.with_doc(_doc_with_rect()):
            v = evaluate("hit_test(100, 100)", {})
            assert v.type == ValueType.NULL

    def test_doc_guard_restores_prior(self):
        outer = _doc_with_rect()
        with doc_primitives.with_doc(outer):
            assert evaluate("hit_test(15, 15)", {}).type == ValueType.PATH
            from document.document import Document
            inner = Document(layers=())
            with doc_primitives.with_doc(inner):
                assert evaluate("hit_test(15, 15)", {}).type == ValueType.NULL
            # Outer restored after inner exit.
            assert evaluate("hit_test(15, 15)", {}).type == ValueType.PATH
        # After outer exit, no doc.
        assert evaluate("hit_test(15, 15)", {}).type == ValueType.NULL

    def test_selection_empty_with_and_without_doc(self):
        doc_primitives._current = None
        assert evaluate("selection_empty()", {}).value is True
        from document.document import Document
        with doc_primitives.with_doc(Document(layers=())):
            assert evaluate("selection_empty()", {}).value is True


# ── Point buffers ────────────────────────────────────────


class TestPointBuffers:
    def test_push_and_length(self):
        point_buffers.clear("test_buf_a")
        assert point_buffers.length("test_buf_a") == 0
        point_buffers.push("test_buf_a", 1.0, 2.0)
        point_buffers.push("test_buf_a", 3.0, 4.0)
        assert point_buffers.length("test_buf_a") == 2
        pts = point_buffers.points("test_buf_a")
        assert pts == [(1.0, 2.0), (3.0, 4.0)]
        point_buffers.clear("test_buf_a")
        assert point_buffers.length("test_buf_a") == 0

    def test_buffer_length_primitive(self):
        point_buffers.clear("test_buf_b")
        for x in (1, 2, 3):
            point_buffers.push("test_buf_b", float(x), 0.0)
        v = evaluate("buffer_length('test_buf_b')", {})
        assert v.value == 3.0
        point_buffers.clear("test_buf_b")


# ── Anchor buffers ───────────────────────────────────────


class TestAnchorBuffers:
    def test_push_creates_corner(self):
        anchor_buffers.clear("test_anc_a")
        anchor_buffers.push("test_anc_a", 10.0, 20.0)
        a = anchor_buffers.first("test_anc_a")
        assert a is not None
        assert a.x == 10.0 and a.y == 20.0
        assert a.hx_in == 10.0 and a.hy_in == 20.0
        assert a.hx_out == 10.0 and a.hy_out == 20.0
        assert not a.smooth
        anchor_buffers.clear("test_anc_a")

    def test_set_last_out_mirrors_in(self):
        anchor_buffers.clear("test_anc_b")
        anchor_buffers.push("test_anc_b", 50.0, 50.0)
        anchor_buffers.set_last_out_handle("test_anc_b", 60.0, 50.0)
        a = anchor_buffers.first("test_anc_b")
        assert a is not None
        assert a.hx_out == 60.0 and a.hy_out == 50.0
        # Mirrored: (2*50 - 60, 2*50 - 50) = (40, 50)
        assert a.hx_in == 40.0 and a.hy_in == 50.0
        assert a.smooth
        anchor_buffers.clear("test_anc_b")

    def test_pop(self):
        anchor_buffers.clear("test_anc_c")
        anchor_buffers.push("test_anc_c", 1.0, 2.0)
        anchor_buffers.push("test_anc_c", 3.0, 4.0)
        assert anchor_buffers.length("test_anc_c") == 2
        anchor_buffers.pop("test_anc_c")
        assert anchor_buffers.length("test_anc_c") == 1
        a = anchor_buffers.first("test_anc_c")
        assert a is not None and a.x == 1.0
        anchor_buffers.clear("test_anc_c")

    def test_close_hit_primitive(self):
        anchor_buffers.clear("test_anc_d")
        anchor_buffers.push("test_anc_d", 0.0, 0.0)
        anchor_buffers.push("test_anc_d", 100.0, 0.0)
        # Cursor at (3, 4) — hypot = 5, within r = 8.
        v = evaluate("anchor_buffer_close_hit('test_anc_d', 3, 4, 8)", {})
        assert v.value is True
        # Too far.
        v2 = evaluate("anchor_buffer_close_hit('test_anc_d', 20, 0, 8)", {})
        assert v2.value is False
        anchor_buffers.clear("test_anc_d")

    def test_hit_finds_handles_and_anchors(self):
        anchor_buffers.clear("test_anc_h")
        anchor_buffers.push("test_anc_h", 0.0, 0.0)
        anchor_buffers.set_last_out_handle("test_anc_h", 50.0, 0.0)
        for x, there in ((3, True), (53, True), (-53, True), (25, False)):
            v = evaluate(f"anchor_buffer_hit('test_anc_h', {x}, 0, 8)", {})
            assert v.value is there, x
        assert evaluate("anchor_buffer_hit('test_anc_none', 0, 0, 8)", {}).value is False
        anchor_buffers.clear("test_anc_h")

    def test_close_hit_uses_hypot_not_naive_squares(self):
        # The reference computes the close-hit distance with math.hypot, which
        # does not overflow on the intermediate square. First anchor at the
        # origin, cursor at (1e200, 1e200): the true distance is 1.414e200,
        # inside a radius of 2e200 — a naive sqrt(dx*dx + dy*dy) would square
        # to 1e400, saturate to +inf, and report a miss. This is the behaviour
        # jas_dioxus and JasSwift are held to. pow(10, 200) stands in for a
        # 1e200 literal because the expression lexer accepts no exponent
        # notation.
        anchor_buffers.clear("test_anc_f")
        anchor_buffers.push("test_anc_f", 0.0, 0.0)
        anchor_buffers.push("test_anc_f", 100.0, 0.0)
        v = evaluate(
            "anchor_buffer_close_hit('test_anc_f', pow(10, 200), "
            "pow(10, 200), 2 * pow(10, 200))",
            {},
        )
        assert v.value is True
        anchor_buffers.clear("test_anc_f")

    def test_close_hit_rejects_short_buffer(self):
        anchor_buffers.clear("test_anc_e")
        anchor_buffers.push("test_anc_e", 0.0, 0.0)
        # Only 1 anchor — close-hit requires >= 2.
        v = evaluate("anchor_buffer_close_hit('test_anc_e', 1, 1, 10)", {})
        assert v.value is False
        anchor_buffers.clear("test_anc_e")
