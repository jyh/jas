"""A transaction opened inside an action's batch takes the action's name (row 415).

OP_LOG.md §9: every production transaction is named. A platform effect or host
write inside ``run_effects(..., model=model, action_name=...)`` that opens and
commits its own transaction through ``model.edit_document`` or ``model.with_txn``
must journal ``action_name`` rather than ``None``. Outside any action batch, a
standalone ``edit_document`` still journals anonymously (``name is None``).
"""

from __future__ import annotations

from workspace_interpreter.effects import run_effects
from workspace_interpreter.state_store import StateStore, _op_layer_on_path

_op_layer_on_path()

from document.document import Document  # noqa: E402
from document.model import Model  # noqa: E402
from geometry.element import Layer, Rect  # noqa: E402


def _doc_with_rect(x: float) -> Document:
    return Document(layers=(Layer(children=(Rect(x=x, y=0.0, width=10.0, height=10.0),)),))


def test_edit_document_inside_action_batch_journals_action_name():
    model = Model(_doc_with_rect(0.0))
    platform_effects = {
        "host.edit_doc": lambda data, _ctx, _store: model.edit_document(
            _doc_with_rect(float(data.get("x", 10.0)))
        ),
    }
    run_effects(
        [{"host.edit_doc": {"x": 10.0}}],
        {},
        StateStore(),
        platform_effects=platform_effects,
        model=model,
        action_name="gradient_reverse",
    )
    assert len(model.journal) == 1
    assert model.journal[0].name == "gradient_reverse", (
        f"edit_document inside an action batch journaled {model.journal[0].name!r}"
    )


def test_with_txn_inside_action_batch_journals_action_name():
    model = Model(_doc_with_rect(0.0))

    def _run(data, _ctx, _store):
        x = float(data.get("x", 20.0))
        model.with_txn(lambda: model.set_document(_doc_with_rect(x)))

    run_effects(
        [{"host.with_txn": {"x": 20.0}}],
        {},
        StateStore(),
        platform_effects={"host.with_txn": _run},
        model=model,
        action_name="set_stroke_cap",
    )
    assert len(model.journal) == 1
    assert model.journal[0].name == "set_stroke_cap", (
        f"with_txn inside an action batch journaled {model.journal[0].name!r}"
    )


def test_standalone_edit_document_outside_action_stays_anonymous():
    model = Model(_doc_with_rect(0.0))
    platform_effects = {
        "host.edit_doc": lambda data, _ctx, _store: model.edit_document(
            _doc_with_rect(float(data.get("x", 10.0)))
        ),
    }
    run_effects(
        [{"host.edit_doc": {"x": 10.0}}],
        {},
        StateStore(),
        platform_effects=platform_effects,
        model=model,
        action_name="gradient_reverse",
    )
    assert model.batch_action_name is None, (
        f"batch_action_name outlived its action: {model.batch_action_name!r}"
    )
    j0 = len(model.journal)
    model.edit_document(_doc_with_rect(30.0))
    assert len(model.journal) == j0 + 1
    assert model.journal[-1].name is None, (
        f"standalone edit_document outside any action journaled {model.journal[-1].name!r}"
    )


def test_explicit_name_txn_wins_and_nested_begin_txn_preserves_it():
    model = Model(_doc_with_rect(0.0))

    def _run(_data, _ctx, _store):
        def body():
            model.name_txn("explicit_inner")
            # A nested no-op begin_txn must not clobber the explicit name.
            model.begin_txn()
            model.set_document(_doc_with_rect(40.0))

        model.with_txn(body)

    run_effects(
        [{"host.with_txn_explicit": {}}],
        {},
        StateStore(),
        platform_effects={"host.with_txn_explicit": _run},
        model=model,
        action_name="outer_action",
    )
    assert len(model.journal) == 1
    assert model.journal[0].name == "explicit_inner", (
        f"explicit name_txn inside batch journaled {model.journal[0].name!r}"
    )


def test_batch_action_name_restores_on_exception_and_nested_batch():
    model = Model(_doc_with_rect(0.0))

    def _boom(_data, _ctx, _store):
        raise RuntimeError("boom")

    try:
        run_effects(
            [{"host.boom": {}}],
            {},
            StateStore(),
            platform_effects={"host.boom": _boom},
            model=model,
            action_name="failing_action",
        )
        raise AssertionError("expected RuntimeError")
    except RuntimeError:
        pass

    assert model.batch_action_name is None, (
        f"batch_action_name leaked after exception: {model.batch_action_name!r}"
    )
    model.edit_document(_doc_with_rect(5.0))
    assert len(model.journal) == 1
    assert model.journal[0].name is None, (
        f"batch name leaked after exception: {model.journal[0].name!r}"
    )

    # Nested run_effects with its own action_name restores the outer batch name.
    def _nested(_data, _ctx, _store):
        run_effects(
            [{"host.with_txn": {"x": 15.0}}],
            {},
            StateStore(),
            platform_effects={
                "host.with_txn": lambda d, _c, _s: model.with_txn(
                    lambda: model.set_document(_doc_with_rect(float(d["x"])))
                ),
            },
            model=model,
            action_name="inner_action",
        )

    run_effects(
        [{"host.nested": {}}, {"host.edit_doc": {"x": 25.0}}],
        {},
        StateStore(),
        platform_effects={
            "host.nested": _nested,
            "host.edit_doc": lambda d, _c, _s: model.edit_document(
                _doc_with_rect(float(d["x"]))
            ),
        },
        model=model,
        action_name="outer_action",
    )
    assert [t.name for t in model.journal] == [None, "inner_action", "outer_action"]
    model.edit_document(_doc_with_rect(35.0))
    assert model.journal[-1].name is None
