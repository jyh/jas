"""`doc.snapshot` in the reference (STATUS-jas row 383, from row 380's census).

27 shipped effect lists open their undo checkpoint with `doc.snapshot`
(nudge, the transform tools' applies, ...). The reference ran the bare
`snapshot` and had NO `doc.snapshot` arm, so every one of those lists ran one
checkpoint short there, in silence until row 380 named it. Rust's engine runs
`doc.snapshot` as it runs the host's `snapshot` (`begin_txn`), so in the
reference the two are one act: `StateStore.snapshot`.
"""

import copy
import json
import pathlib

from workspace_interpreter.effects import run_effects
from workspace_interpreter.state_store import StateStore, _op_layer_on_path

ROOT = pathlib.Path(__file__).resolve().parents[2]


def _store() -> StateStore:
    _op_layer_on_path()
    from geometry.svg import svg_to_document
    from geometry.test_json import document_to_test_json
    text = (ROOT / "test_fixtures" / "svg" / "two_rects.svg").read_text(encoding="utf-8")
    return StateStore(document=json.loads(document_to_test_json(svg_to_document(text))))


def test_doc_snapshot_opens_a_checkpoint_as_snapshot_does():
    a, b = _store(), _store()
    b._document = copy.deepcopy(a._document)
    run_effects([{"snapshot": None}], {}, a)
    run_effects([{"doc.snapshot": {}}], {}, b)
    assert len(a.snapshots()) == 1, "CONTROL: the bare snapshot opens one checkpoint"
    assert len(b.snapshots()) == len(a.snapshots()), "doc.snapshot opens the same checkpoint"
    assert b._document == a._document


def test_doc_snapshot_is_named_by_no_diagnostic():
    d: list = []
    run_effects([{"doc.snapshot": {}}], {}, _store(), diagnostics=d)
    assert [x for x in d if x.get("reason") == "unknown_effect"] == []
