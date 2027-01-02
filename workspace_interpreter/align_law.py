"""The Align-panel apply law — the reference interpreter's executable meaning.

Mirrors Rust's ``jas_dioxus/src/interpreter/align_host.rs``.

The fourteen Align panel buttons dispatch actions whose own effect keys
(``align_left`` ... ``distribute_horizontal_spacing``) each snapshot and then
run one of the fourteen align/distribute operations over the document's current
selection. The geometry lives in the live ``jas/algorithms/align.py`` and the
bake in ``jas/geometry/element.py`` (``translate_element``); this module reads
the Align panel's state keys (``workspace/panels/align.yaml``), resolves
element bounds through the document resolver (RESOLVEDALIGN), picks the
reference (selection union, current artboard, or designated key object), runs
the operation, and returns the updated document (or ``None`` when nothing
moves).
"""

from __future__ import annotations

from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from typing import Any

#: The Align panel's id: the store scope its keys live in
#: (``workspace/panels/align.yaml``).
ALIGN_PANEL: str = "align_panel_content"

#: The Align panel's state keys, as ``workspace/panels/align.yaml`` declares
#: them. Mirrors Rust's ``AlignInput::PANEL_KEYS``.
PANEL_KEYS: tuple[str, ...] = (
    "align_to",
    "key_object_path",
    "distribute_spacing_value",
    "use_preview_bounds",
)

#: The fourteen Align operations, named by their effect keys.
#: Mirrors Rust's ``AlignOp::from_key``.
ALIGN_OPS: tuple[str, ...] = (
    "align_left",
    "align_horizontal_center",
    "align_right",
    "align_top",
    "align_vertical_center",
    "align_bottom",
    "distribute_left",
    "distribute_horizontal_center",
    "distribute_right",
    "distribute_top",
    "distribute_vertical_center",
    "distribute_bottom",
    "distribute_vertical_spacing",
    "distribute_horizontal_spacing",
)

_ALIGN_OP_SET: frozenset[str] = frozenset(ALIGN_OPS)

_ALIGN_TO_VALUES: frozenset[str] = frozenset({
    "selection",
    "artboard",
    "key_object",
})


def is_align_op(key: str) -> bool:
    """True when ``key`` is one of the fourteen Align operation effect keys."""
    return key in _ALIGN_OP_SET


def path_value(val: Any) -> tuple[int, ...] | None:
    """Read an element path from a panel state value: ``{"__path__": [..]}``
    or a bare list/tuple of non-negative ints; anything else is ``None``.
    Mirrors Rust's ``align_host::path_value``.
    """
    if val is None:
        return None
    if isinstance(val, Mapping):
        arr = val.get("__path__")
        if not isinstance(arr, (list, tuple)):
            return None
    elif isinstance(val, (list, tuple)):
        arr = val
    else:
        return None
    out: list[int] = []
    for item in arr:
        if isinstance(item, int) and not isinstance(item, bool) and item >= 0:
            out.append(item)
        else:
            return None
    return tuple(out)


def key_object_survives(previous, document, key: tuple[int, ...]) -> bool:
    """Whether a designated Align key object survives a document write.

    ALIGN.md §Panel state clears the key object when "the selection changes
    and the previously-designated key is no longer among the selected
    elements". The key is an element held as a path, so after a write that
    changes the selection it survives only while its path is still selected
    AND the element at that path is the one that was there (Group puts the
    new group at the key's path and selects it). A write that leaves the
    selection unchanged keeps the key, even when it moves the key.

    Mirrors Rust's ``Model::watch_key_across``
    (``jas_dioxus/src/document/model.rs``) and Swift's
    ``syncAlignKeyObjectFromSelection``
    (``JasSwift/Sources/Interpreter/Effects.swift``).
    """
    if previous.selection == document.selection:
        return True
    if not any(tuple(es.path) == key for es in document.selection):
        return False
    before = previous.get_element_opt(key)
    after = document.get_element_opt(key)
    return before is not None and after is not None and (before is after or before == after)


@dataclass(frozen=True)
class AlignInput:
    """Everything an align operation reads besides the document.

    Mirrors Rust's ``align_host::AlignInput``.
    """

    align_to: str = "selection"
    key_object_path: tuple[int, ...] | None = None
    distribute_spacing: float = 0.0
    use_preview_bounds: bool = False
    artboard_selection: tuple[str, ...] = ()

    @classmethod
    def from_panel_state(
        cls,
        panel: Mapping[str, Any] | None,
        artboard_selection: Sequence[str] = (),
    ) -> "AlignInput":
        """Build the input from the Align panel's state mapping and the
        Artboards panel's selected artboard ids. A missing or mistyped value
        reads as the declared default.
        """
        align_to_key, key_object_path_key, gap_key, preview_key = PANEL_KEYS
        p = panel if isinstance(panel, Mapping) else {}
        raw_to = p.get(align_to_key)
        align_to = raw_to if isinstance(raw_to, str) and raw_to in _ALIGN_TO_VALUES else "selection"
        key_object_path = path_value(p.get(key_object_path_key))
        raw_gap = p.get(gap_key)
        if isinstance(raw_gap, (int, float)) and not isinstance(raw_gap, bool):
            distribute_spacing = float(raw_gap)
        else:
            distribute_spacing = 0.0
        use_preview_bounds = p.get(preview_key) is True
        ab_sel = tuple(s for s in artboard_selection if isinstance(s, str))
        return cls(
            align_to=align_to,
            key_object_path=key_object_path,
            distribute_spacing=distribute_spacing,
            use_preview_bounds=use_preview_bounds,
            artboard_selection=ab_sel,
        )

    def explicit_gap(self) -> float | None:
        """Distribute Spacing's explicit gap: ``distribute_spacing`` in
        key-object mode with a designated key, else ``None`` (average mode).
        Mirrors Rust's ``AlignInput::explicit_gap``.
        """
        if self.align_to == "key_object" and self.key_object_path is not None:
            return self.distribute_spacing
        return None


def _current_artboard(artboards: Sequence[Any], artboard_selection: Sequence[str]):
    """First artboard whose id is selected in the Artboards panel, else the
    first artboard, else ``None``. Mirrors Rust's
    ``document::artboard::current_artboard``.
    """
    sel = set(artboard_selection)
    if sel:
        for ab in artboards:
            if ab.id in sel:
                return ab
    return artboards[0] if artboards else None


def apply_align_to_document(
    doc,
    op: str,
    align_panel: Mapping[str, Any] | None,
    artboard_selection: Sequence[str] = (),
):
    """Run one of the fourteen Align operations over ``doc``'s current
    selection. Returns the updated ``Document``, or ``None`` when ``op`` is
    unknown or nothing moves.

    Pure function over ``doc``; callers commit the returned document through
    ``Model.edit_document``.
    """
    if not is_align_op(op):
        return None

    inp = AlignInput.from_panel_state(align_panel, artboard_selection)

    from algorithms import align as aa
    from document.controller import element_moved_on_page
    from document.together import moves_on_page, settle_copies
    from geometry.element import Rect
    from workspace_interpreter.effects import _element_evaluated_bbox

    # Align works on the boxes the page shows: each element's own box through
    # its transform and its ancestors'. They go to the algorithm as plain
    # rectangles, so it needs no document.
    leaf = "bounds" if inp.use_preview_bounds else "geometric_bounds"
    resolver_box: list[Any] = [None]
    elements = []
    for es in doc.selection:
        if doc.get_element_opt(es.path) is not None:
            box = _element_evaluated_bbox(doc, es.path, leaf, resolver_box)
            elements.append((es.path, Rect(*box)))
    # The artboard is a reference for one alone too; Distribute asks for its
    # three itself.
    if len(elements) < (1 if inp.align_to == "artboard" else 2):
        return None

    def bounds_fn(e):
        return e.geometric_bounds()

    if inp.align_to == "selection":
        refs = [e for _, e in elements]
        reference = aa.AlignReference.selection(aa.union_bounds(refs, bounds_fn))
    elif inp.align_to == "artboard":
        ab = _current_artboard(doc.artboards, inp.artboard_selection)
        if ab is not None:
            reference = aa.AlignReference.artboard((ab.x, ab.y, ab.width, ab.height))
        else:
            refs = [e for _, e in elements]
            reference = aa.AlignReference.artboard(aa.union_bounds(refs, bounds_fn))
    else:  # "key_object"
        if inp.key_object_path is None:
            return None
        # ALIGN.md §Panel state: a key object that is no longer selected is no
        # key. Mirrors Rust (align_host.rs) and Swift (Effects.swift).
        if not any(tuple(es.path) == inp.key_object_path for es in doc.selection):
            return None
        key_elem = next(
            (e for p, e in elements if tuple(p) == inp.key_object_path), None)
        if key_elem is None:
            return None
        reference = aa.AlignReference.key_object(bounds_fn(key_elem), inp.key_object_path)

    if op == "align_left":
        translations = aa.align_left(elements, reference, bounds_fn)
    elif op == "align_horizontal_center":
        translations = aa.align_horizontal_center(elements, reference, bounds_fn)
    elif op == "align_right":
        translations = aa.align_right(elements, reference, bounds_fn)
    elif op == "align_top":
        translations = aa.align_top(elements, reference, bounds_fn)
    elif op == "align_vertical_center":
        translations = aa.align_vertical_center(elements, reference, bounds_fn)
    elif op == "align_bottom":
        translations = aa.align_bottom(elements, reference, bounds_fn)
    elif op == "distribute_left":
        translations = aa.distribute_left(elements, reference, bounds_fn)
    elif op == "distribute_horizontal_center":
        translations = aa.distribute_horizontal_center(elements, reference, bounds_fn)
    elif op == "distribute_right":
        translations = aa.distribute_right(elements, reference, bounds_fn)
    elif op == "distribute_top":
        translations = aa.distribute_top(elements, reference, bounds_fn)
    elif op == "distribute_vertical_center":
        translations = aa.distribute_vertical_center(elements, reference, bounds_fn)
    elif op == "distribute_bottom":
        translations = aa.distribute_bottom(elements, reference, bounds_fn)
    elif op == "distribute_vertical_spacing":
        translations = aa.distribute_vertical_spacing(
            elements, reference, inp.explicit_gap(), bounds_fn,
        )
    elif op == "distribute_horizontal_spacing":
        translations = aa.distribute_horizontal_spacing(
            elements, reference, inp.explicit_gap(), bounds_fn,
        )
    else:
        return None

    if not translations:
        return None

    new_doc = doc
    # A live copy goes as far as it is asked to, whatever its original brings it
    # (SYMBOLS.md section 7, Move). One that stands right already goes nowhere,
    # and has that to keep to.
    shifted = {tuple(t.path) for t in translations}
    stay = [tuple(p) for p, _ in elements if tuple(p) not in shifted]
    moves = moves_on_page(doc, [(tuple(t.path), (t.dx, t.dy)) for t in translations] + [(p, (0.0, 0.0)) for p in stay])
    for path in stay:
        was = doc.get_element(path)
        now = settle_copies(was, moves)
        if now != was:
            new_doc = new_doc.replace_element(path, now)
    for t in translations:
        moved = element_moved_on_page(new_doc, t.path, t.dx, t.dy)
        if moved is not None:
            new_doc = new_doc.replace_element(t.path, settle_copies(moved, moves))
    return new_doc
