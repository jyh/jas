"""Document controller (MVC pattern).

The Controller provides mutation operations on the Model's document.
Since the Document is immutable, mutations produce a new Document
that replaces the old one in the Model.
"""

from collections.abc import Callable
import dataclasses
from dataclasses import dataclass, replace
import math

from document.document import (
    Document, ElementPath, ElementSelection, Selection,
    SelectionKind, _SelectionAll, _SelectionPartial,
    selection_all, selection_kind_is_all, selection_partial,
)
from geometry.element import (
    ClosePath, Element, Fill, Gradient, Group, Layer, LineTo, Mask, MoveTo,
    Path, PathCommand, Polygon, Stroke, StrokeWidthPoint, Transform,
    TransformedElem, Visibility,
    clear_ids, control_point_count, control_points, move_control_points,
    remap_cp_selection_after_move, map_paintable, paintable_leaves,
    move_path_handle as _move_path_handle,
    with_fill as _with_fill, with_stroke as _with_stroke,
    with_fill_gradient as _with_fill_gradient,
    with_stroke_gradient as _with_stroke_gradient,
    put_stroke_brush_on as _put_stroke_brush_on,
    with_stroke_brush_overrides as _with_stroke_brush_overrides,
    with_width_points as _with_width_points,
    with_mask as _with_mask,
    element_fill as _element_fill, element_stroke as _element_stroke,
)
from algorithms.hit_test import (
    element_intersects_rect, point_in_rect,
)
from document.model import Model


# ── Opacity-mask helpers (OPACITY.md § States) ───────────────

def first_mask(document) -> Mask | None:
    """Return the mask on the first selected element, if any. Drives
    the first-element-wins toggles in the Opacity panel (disable,
    unlink, and the MAKE_MASK_BUTTON label flip).
    """
    if not document.selection:
        return None
    # The selection is ordered (D6), so "first" is its first entry that
    # resolves, as Rust's `first_mask`. Until 2026-11-09 it was a frozenset
    # and this took the least path.
    for es in Selection.of(document.selection):
        elem = document.get_element_opt(es.path)
        if elem is not None:
            return elem.mask
    return None


def selection_has_mask(document) -> bool:
    """True when every selected element has an opacity mask attached.
    Mixed selections (some masked, some not) count as "no mask" per
    OPACITY.md § States.
    """
    if not document.selection:
        return False
    for es in document.selection:
        try:
            if document.get_element(es.path).mask is None:
                return False
        except Exception:
            return False
    return True


# ── Symbols helpers (SYMBOLS.md §7) ──────────────────────────

def _find_element_by_id(document, id: str) -> Element | None:
    """Find the first id-bearing element named ``id``, searching
    ``document.symbols`` (sorted-by-id for determinism, matching every
    order-dependent symbols site) then ``document.layers`` in pre-order. A
    pure lookup — no entropy — used by ``Controller.detach`` to resolve an
    instance's target across both the off-canvas master store and the canvas
    tree (SYMBOLS.md §7). Returns the element it finds (frozen dataclasses are
    immutable, so callers copy via ``dataclasses.replace``). Mirrors the Rust
    ``find_element_by_id``.
    """
    def walk(elem: Element) -> Element | None:
        if getattr(elem, "id", None) == id:
            return elem
        if isinstance(elem, Group):  # Group/Layer carry children
            for child in elem.children:
                found = walk(child)
                if found is not None:
                    return found
        elif isinstance(elem, TransformedElem):
            return walk(elem.child)
        return None

    # Symbols first, in sorted-by-id order (the §2 deterministic-order rule).
    sorted_masters = sorted(
        document.symbols, key=lambda m: getattr(m, "id", None) or "")
    for master in sorted_masters:
        found = walk(master)
        if found is not None:
            return found
    # Then the layer tree.
    for layer in document.layers:
        found = walk(layer)
        if found is not None:
            return found
    return None


def selection_to_ids(doc: Document) -> list[str]:
    """Resolve the current selection to the stable ``id``s of the selected
    elements, in document order (OP_LOG.md §9 / Fork 4: the ``targets`` of a
    journaled op). Id-less selected elements are silently dropped (a recorded
    source must carry an id — a documented prerequisite, not a bug).

    In the selection's own order (D6), as Rust's ``selection_to_ids`` walks
    its Vec; until 2026-11-09 the selection was a frozenset and this sorted
    by path. One definition reused by the production ``op_apply`` path and
    the harness so both populate ``targets`` identically.
    """
    out: list[str] = []
    for es in Selection.of(doc.selection):
        try:
            elem = doc.get_element(es.path)
        except Exception:
            continue
        eid = getattr(elem, "id", None)
        if eid is not None:
            out.append(eid)
    return out


_CHARACTER_ATTRIBUTES = ("font_family", "font_size", "font_weight", "font_style", "fill")


def _tspan_with_attribute(ts, attribute: str, value: str):
    """``ts`` with its override for ``attribute`` set to ``value``. An
    unsupported name, or a ``font_size`` that is not a number, leaves it
    unchanged. Mirrors Rust ``apply_attr_to_tspan``."""
    if attribute not in _CHARACTER_ATTRIBUTES:
        return ts
    if attribute == "font_size":
        try:
            return replace(ts, font_size=float(value))
        except ValueError:
            return ts
    if attribute == "fill":
        from geometry.element import Color, Fill
        from geometry.tspan import TSPAN_FILL_NONE
        if value.strip().lower() == "none":
            return replace(ts, fill=TSPAN_FILL_NONE)
        c = Color.from_hex(value.strip())
        if c is None:
            return ts
        return replace(ts, fill=Fill(color=c, opacity=1.0))
    return replace(ts, **{attribute: value})


def _tspan_omit_identity(ts, parent, attribute: str):
    """Clear ``ts``'s override for ``attribute`` when it equals the parent
    element's own value, so a range set back to the element's value leaves
    no override behind. Mirrors Rust ``omit_text_identity`` /
    ``omit_textpath_identity``."""
    if attribute not in _CHARACTER_ATTRIBUTES:
        return ts
    if attribute == "fill":
        if ts.effective_fill(parent.fill) == parent.fill:
            return replace(ts, fill=None)
        return ts
    if getattr(ts, attribute) == getattr(parent, attribute):
        return replace(ts, **{attribute: None})
    return ts


def element_ids(doc: Document) -> set[str]:
    """Every element id in ``doc``: the layers' trees and the symbol masters,
    a compound shape's operands and a transformed element's child included,
    never a reference's or a recorded/generated element's contents. Mirrors
    Rust ``Document::element_ids`` and Swift ``Document.elementIds``."""
    out: set[str] = set()

    def walk(elem) -> None:
        if getattr(elem, "id", None) is not None:
            out.add(elem.id)
        for c in getattr(elem, "children", None) or ():
            walk(c)
        for c in getattr(elem, "operands", None) or ():
            walk(c)
        child = getattr(elem, "child", None)
        if child is not None:
            walk(child)
        mask = getattr(elem, "mask", None)
        if mask is not None:
            walk(mask.subtree)

    for layer in doc.layers:
        walk(layer)
    for master in doc.symbols:
        walk(master)
    return out


def _mint_ids(doc: Document, count: int, mint: Callable[[], str]) -> list[str] | None:
    """``count`` ids, each retried up to 100 times against every id already in
    ``doc`` (:func:`element_ids`), or None when the mint keeps colliding.
    Mirrors Rust ``mint_unique_ids``."""
    existing = element_ids(doc)
    ids = []
    for _ in range(count):
        for _ in range(100):
            candidate = mint()
            if candidate not in existing:
                existing.add(candidate)
                ids.append(candidate)
                break
        else:
            return None
    return ids


def new_symbol_ops(doc: Document, mint: Callable[[], str] | None = None) -> list[dict] | None:
    """The one value-in-op op Make Symbol applies (SYMBOLS.md §7), or None (a
    no-op) unless exactly ONE element is wholly selected, or the mint fails:
    ``make_symbol`` of its path with a minted master id and reference id (an
    element that has an id keeps it as the master's: :func:`new_symbol_master`
    reads which). Rust ``symbols_host::new_symbol_ops``."""
    from document.artboard import generate_element_id
    sel = list(doc.selection)
    if len(sel) != 1 or not isinstance(sel[0].kind, _SelectionAll):
        return None
    ids = _mint_ids(doc, 2, mint or generate_element_id)
    if ids is None:
        return None
    return [{"op": "make_symbol", "path": list(sel[0].path), "master_id": ids[0], "ref_id": ids[1]}]


def new_symbol_master(doc: Document, path) -> str | None:
    """The master a Make Symbol at ``path`` made, read from the document
    AFTER the op: the target of the reference now at ``path``, else None.
    Rust ``symbols_host::new_symbol_master``."""
    from geometry.element import ReferenceElem
    try:
        elem = doc.get_element(tuple(path))
    except (ValueError, IndexError, KeyError):
        return None
    return elem.target if isinstance(elem, ReferenceElem) else None


def place_instance_ops(doc: Document, master_id: str | None,
                       mint: Callable[[], str] | None = None) -> list[dict] | None:
    """The one value-in-op op the Symbols panel's Place Instance applies, or
    None (a no-op) when no master is named or the mint fails: ``place_instance``
    of ``master_id`` with a freshly minted reference id (SYMBOLS.md §7). Rust
    ``symbols_host`` (``place_instance``) mints and applies the same op."""
    from document.artboard import generate_element_id
    if not master_id:
        return None
    ids = _mint_ids(doc, 1, mint or generate_element_id)
    if ids is None:
        return None
    return [{"op": "place_instance", "master_id": master_id, "ref_id": ids[0]}]


def seed_gradient(solid: "Color | None") -> Gradient:
    """The seed table's gradient (GRADIENT.md §Promotion to gradient): from a
    solid colour ``C``, ``[C@0, #ffffff@100]``; from none,
    ``[#000000@0, #ffffff@100]``; linear, 0°, 100 %, classic, no dither,
    within. Rust ``Gradient::seed``, Swift ``seedGradient``."""
    from geometry.element import GradientStop
    first = "#" + solid.to_hex() if solid is not None else "#000000"
    return Gradient(stops=(GradientStop(first, 0), GradientStop("#ffffff", 100)))


def promote_leaf_to_gradient(e: Element, fill_on_top: bool) -> Element:
    """``e`` with its active attribute (fill when ``fill_on_top``, else
    stroke) promoted from its own solid colour's seed, or ``e`` itself when
    that attribute already holds a gradient or ``e`` cannot carry one."""
    if fill_on_top:
        if getattr(e, "fill_gradient", True) is not None:
            return e
        return _with_fill_gradient(e, seed_gradient(e.fill.color if e.fill else None))
    if getattr(e, "stroke_gradient", True) is not None:
        return e
    return _with_stroke_gradient(e, seed_gradient(e.stroke.color if e.stroke else None))


def promote_to_gradient_ops(doc: Document, fill_on_top: bool) -> list[dict]:
    """The one op the fill/stroke widget's Gradient button applies
    (GRADIENT.md §Fill-type coupling: "ensure the active attribute is a
    gradient object"): ``promote_to_gradient`` of the active attribute, or
    nothing when no selected member would change (nothing selected, every member
    already a gradient, or no member able to carry one), so a click that changes nothing builds no op. The
    op is selection-relative: each member's seed is a function of the
    document it applies to. Rust ``gradient_host::promote_to_gradient_ops``,
    Swift ``promoteToGradientOps``."""
    for es in doc.selection:
        try:
            elem = doc.get_element(es.path)
        except (ValueError, IndexError, KeyError):
            continue
        if map_paintable(elem, lambda e: promote_leaf_to_gradient(e, fill_on_top)) != elem:
            return [{"op": "promote_to_gradient", "fill_on_top": bool(fill_on_top)}]
    return []


def demote_leaf_to_solid(e: Element, fill_on_top: bool) -> Element:
    """``e`` with its active attribute's gradient (fill when ``fill_on_top``,
    else stroke) demoted to a solid of the gradient's FIRST stop
    (GRADIENT.md §Demotion to solid), or ``e`` itself when that attribute
    holds no gradient. The solid's other properties (a fill's opacity, a
    stroke's width, caps, dashes) are kept; a member with no solid under the
    gradient gets one with the defaults. A gradient with no stops is
    discarded and the solid left as it was. Rust ``demote_leaf_to_solid``."""
    from geometry.element import Color
    g = getattr(e, "fill_gradient" if fill_on_top else "stroke_gradient", None)
    if g is None:
        return e
    first = Color.from_hex(g.stops[0].color) if g.stops else None
    if fill_on_top:
        e = _with_fill_gradient(e, None)
        if first is not None:
            e = _with_fill(e, replace(e.fill, color=first) if e.fill else Fill(first))
        return e
    e = _with_stroke_gradient(e, None)
    if first is not None:
        e = _with_stroke(e, replace(e.stroke, color=first) if e.stroke else Stroke(first))
    return e


def demote_to_solid_ops(doc: Document, fill_on_top: bool) -> list[dict]:
    """The one op the fill/stroke widget's Color button applies ahead of its
    null guard (GRADIENT.md §Demotion to solid): ``demote_to_solid`` of the
    active attribute, or nothing when no selected member holds a gradient
    there, so a click that changes nothing builds no op. Selection-relative,
    as ``promote_to_gradient``. Rust ``gradient_host::demote_to_solid_ops``,
    Swift ``demoteToSolidOps``."""
    for es in doc.selection:
        try:
            elem = doc.get_element(es.path)
        except (ValueError, IndexError, KeyError):
            continue
        if map_paintable(elem, lambda e: demote_leaf_to_solid(e, fill_on_top)) != elem:
            return [{"op": "demote_to_solid", "fill_on_top": bool(fill_on_top)}]
    return []


def promote_to_concept_ops(doc: Document, registry: dict) -> list[dict] | None:
    """The one op Object > Promote to Concept applies (CONCEPTS.md §10), or
    None (a no-op) unless exactly one polygon or polyline is selected and a
    registered concept's fitter matches it: ``promote_to_concept`` of its
    path, replacing it with a Generated instance. The element's transform is
    baked into its points (the fitter sees world space); concepts are tried
    in sorted-id order and the first fitter returning at least k + 3 numbers
    (k params, then cx, cy, rot) wins; the instance is placed at
    translate(cx, cy) · rotate(rot). A non-number in the fitter's list reads
    0. Rust ``symbols_host::promote_to_concept_ops``, Swift
    ``ConceptsPanel.promoteToConceptOps``."""
    from geometry.element import Polygon, Polyline, Transform
    from workspace_interpreter.expr import evaluate
    if len(doc.selection) != 1:
        return None
    path = next(iter(doc.selection)).path
    try:
        elem = doc.get_element(path)
    except (ValueError, IndexError, KeyError):
        return None
    if not isinstance(elem, (Polygon, Polyline)):
        return None
    pts = [elem.transform.apply_point(x, y) if elem.transform else (x, y) for x, y in elem.points]
    ctx = {"shape": {"points": [[x, y] for x, y in pts]}}
    for concept_id in sorted(registry or {}):
        concept = registry[concept_id]
        fitter = concept.get("fitter") if isinstance(concept, dict) else None
        if not isinstance(fitter, str):
            continue
        items = evaluate(fitter, ctx).value
        if not isinstance(items, list):
            continue
        names = [p["name"] for p in concept.get("params") or () if isinstance(p, dict) and isinstance(p.get("name"), str)]
        k = len(names)
        if len(items) < k + 3:
            continue  # malformed: k params, then cx, cy, rot
        nums = [float(v) if isinstance(v, (int, float)) and not isinstance(v, bool) else 0.0 for v in items]
        t = Transform.translate(nums[k], nums[k + 1]).multiply(Transform.rotate(nums[k + 2]))
        return [{"op": "promote_to_concept", "path": list(path), "concept_id": concept_id,
                 "params": dict(zip(names, nums[:k])), "transform": [t.a, t.b, t.c, t.d, t.e, t.f]}]
    return None


def delete_symbol_ops(doc: Document, master) -> list[dict] | None:
    """The one op the Symbols panel's Delete Symbol applies (SYMBOLS.md §7),
    or None (a no-op) unless ``master`` names a master in the store:
    ``delete_symbol`` of that id. Its instances are left in place, resolving
    to nothing. Rust ``symbols_host::delete_symbol_ops``, Swift
    ``SymbolsPanel.deleteSymbolOps``."""
    if not isinstance(master, str) or not any(m.id == master for m in doc.symbols):
        return None
    return [{"op": "delete_symbol", "master_id": master}]


def symbol_label(index: int, master) -> str:
    """What the Symbols panel calls the master at ``index``: its name, or
    ``Symbol`` and its place from 1. Rust ``symbols_host::symbol_label``."""
    return getattr(master, "name", None) or f"Symbol {index + 1}"


def duplicate_symbol_ops(doc: Document, master,
                         mint: Callable[[], str] | None = None) -> list[dict] | None:
    """The one value-in-op op Duplicate Symbol applies (PANELS.md), or None (a
    no-op) unless ``master`` names a master: ``duplicate_symbol`` of it with a
    minted id, named as the panel shows the master with ``copy`` after it. Rust
    ``symbols_host::run_duplicate_symbol``."""
    from document.artboard import generate_element_id
    at = next((i for i, m in enumerate(doc.symbols) if isinstance(master, str) and m.id == master), None)
    ids = None if at is None else _mint_ids(doc, 1, mint or generate_element_id)
    if ids is None:
        return None
    return [{"op": "duplicate_symbol", "master_id": master, "new_id": ids[0],
             "name": f"{symbol_label(at, doc.symbols[at])} copy"}]


def _redefining(doc: Document):
    """``(path, element)`` of what Redefine Symbol takes: the one selected
    element, whole and no layer; else None."""
    from geometry.element import Layer
    sel = list(doc.selection)
    if len(sel) != 1 or not isinstance(sel[0].kind, _SelectionAll):
        return None
    elem = doc.get_element_opt(sel[0].path)
    return None if elem is None or isinstance(elem, Layer) else (tuple(sel[0].path), elem)


def redefinable_symbols(doc: Document) -> list[str]:
    """``active_document.redefinable_symbols`` (runtime_contexts.yaml): the
    masters the selected element can become, those it shows neither whole nor
    in part.
    Rust ``symbols_host::redefinable_symbols``."""
    from document.dependency_index import ids_shown_by, ids_within
    taken = _redefining(doc) if doc.symbols else None
    if taken is None:
        return []
    shown = ids_shown_by(doc, taken[1])
    return [m.id for m in doc.symbols if m.id and not ids_within(m) & shown]


def redefine_symbol_ops(doc: Document, master, bounds: Callable,
                        mint: Callable[[], str] | None = None) -> list[dict]:
    """Redefine Symbol (LIVE.md), as value-in-op ops: the master's name on the
    selected element, the move that keeps the other instances where they are,
    ``redefine`` with the element's own id for the instance (or a minted one),
    and the move back. Empty unless ``master`` is one of
    :func:`redefinable_symbols`. ``bounds`` gives an element's box as its
    parent sees it, or None. Rust ``symbols_host::redefine_symbol_ops``."""
    from document.artboard import generate_element_id
    from geometry.element import Transform
    if master not in redefinable_symbols(doc):
        return []
    path, elem = _redefining(doc)
    old = next(m for m in doc.symbols if m.id == master)
    ids = [elem.id] if elem.id else _mint_ids(doc, 1, mint or generate_element_id)
    if ids is None:
        return []
    ops: list[dict] = []
    if elem.name != old.name:
        ops.append({"op": "set_element_name", "path": list(path), "name": old.name or ""})
    there, here = bounds(old), bounds(elem)
    around = _accumulated_transform(doc, path, include_own=False) or Transform()
    move = None
    whole = _accumulated_transform(doc, path) or Transform()
    if there is not None and here is not None and whole.inverse() is not None:
        dx = (there[0] + there[2] / 2) - (here[0] + here[2] / 2)
        dy = (there[1] + there[3] / 2) - (here[1] + here[3] / 2)
        move = (around.a * dx + around.c * dy, around.b * dx + around.d * dy)
        if move == (0, 0) or not all(math.isfinite(v) for v in move):
            move = None
    if move:
        ops.append({"op": "move_selection", "dx": move[0], "dy": move[1]})
    ops.append({"op": "redefine", "master_id": master, "path": list(path), "ref_id": ids[0]})
    if move:
        ops.append({"op": "move_selection", "dx": -move[0], "dy": -move[1]})
    return ops


def selected_instances(doc: Document) -> list:
    """``(path, id)`` of each instance Detach Instance takes: the wholly
    selected references that show something. Their number is
    ``active_document.selected_instances``. Rust
    ``symbols_host::selected_instances``."""
    from geometry.element import ReferenceElem
    from geometry.live import DocResolver
    resolver = DocResolver(doc)
    found = []
    for es in doc.selection:
        elem = doc.get_element_opt(es.path) if isinstance(es.kind, _SelectionAll) else None
        if isinstance(elem, ReferenceElem) and elem.drawn(resolver) is not None:
            found.append((list(es.path), elem.id))
    return found


def has_stroke_to_outline(doc: Document) -> bool:
    """``active_document.selection_has_stroke_to_outline`` (STROKES.md, Outline
    Stroke): a stroke on something selected, at any depth, that is no text and
    not locked. Rust ``Controller::has_stroke_to_outline``."""
    from dataclasses import replace
    from geometry.element import Group, ReferenceElem, Text, TextPath, TransformedElem
    from geometry.live import DocResolver
    resolver = DocResolver(doc)

    def seen(elem, open_targets) -> bool:
        if elem.locked or isinstance(elem, (Text, TextPath)):
            return False
        if isinstance(elem, Group):
            return any(seen(c, open_targets) for c in elem.children)
        if isinstance(elem, ReferenceElem):
            original = None if elem.target in open_targets else elem.drawn(resolver)
            # The copy has a lock of its own; its original's does not count.
            return original is not None and seen(replace(original, locked=False), open_targets | {elem.target})
        if isinstance(elem, TransformedElem):
            return seen(elem.child, open_targets)
        stroke = getattr(elem, "stroke", None)
        return stroke is not None and bool(
            stroke.width > 0 or getattr(elem, "width_points", ()) or getattr(elem, "stroke_brush", None))

    def found(es) -> bool:
        elem = None if doc.effective_locked(es.path) else doc.get_element_opt(es.path)
        return elem is not None and seen(elem, frozenset())

    return any(found(es) for es in doc.selection)


def detach_instances_ops(doc: Document) -> list[dict]:
    """Detach Instance (LIVE.md): ``detach`` of each of
    :func:`selected_instances`, which then gets the instance's id again. Rust
    ``symbols_host::detach_instances_ops``."""
    return [op for path, own in selected_instances(doc) for op in (
        {"op": "detach", "path": path}, {"op": "assign_id", "path": path, "id": own}) if op.get("id", True)]


def apply_concept_operation_ops(doc: Document, op_id, concept: dict | None) -> list[dict] | None:
    """The one value-in-op op a Concepts-panel operation button applies
    (CONCEPTS.md §9), or None (a no-op) unless exactly one generated instance
    is selected, ``concept`` is its concept, and that concept declares an
    operation ``op_id`` whose ``set:`` expressions, evaluated over the
    instance's CURRENT params (bound under ``param``), give at least one
    number: ``apply_concept_operation`` of its path with those numbers as
    ``changes``. An expression that is not a string, or does not evaluate to a
    number, is skipped, and so is a number equal to the param's current value:
    an operation that changes nothing builds no op (Remove Side at 3). Rust ``symbols_host::apply_concept_operation_ops``,
    Swift ``ConceptsPanel.applyConceptOperationOps``."""
    from geometry.element import GeneratedElem
    from workspace_interpreter.expr import evaluate
    from workspace_interpreter.expr_types import ValueType
    if not isinstance(op_id, str) or len(doc.selection) != 1 or not isinstance(concept, dict):
        return None
    path = next(iter(doc.selection)).path
    try:
        elem = doc.get_element(path)
    except (ValueError, IndexError, KeyError):
        return None
    if not isinstance(elem, GeneratedElem):
        return None
    operation = next((o for o in concept.get("operations") or () if isinstance(o, dict) and o.get("id") == op_id), None)
    sets = operation.get("set") if operation else None
    if not isinstance(sets, dict):
        return None
    ctx = {"param": dict(elem.params)}
    changes = {}
    for name, src in sets.items():
        if isinstance(src, str):
            r = evaluate(src, ctx)
            current = elem.params.get(name)
            # A change equal to the current value is no change.
            if r.type == ValueType.NUMBER and not (
                    isinstance(current, (int, float)) and not isinstance(current, bool)
                    and float(current) == float(r.value)):
                changes[name] = r.value
    if not changes:
        return None
    return [{"op": "apply_concept_operation", "path": list(path), "op_id": op_id, "changes": changes}]


def concept_default_params(concept: dict | None) -> dict:
    """A concept's declared default params (``params: [{name, default}]``) as
    a params object. Mirrors Rust ``symbols_host::concept_default_params`` and
    Swift ``ConceptsPanel.defaultParams``."""
    out: dict = {}
    for p in (concept or {}).get("params") or ():
        if isinstance(p, dict) and isinstance(p.get("name"), str) and "default" in p:
            out[p["name"]] = p["default"]
    return out


def place_concept_instance_ops(doc: Document, concept_id: str | None, concept: dict | None,
                               mint: Callable[[], str] | None = None) -> list[dict] | None:
    """The one value-in-op op the Concepts panel's Place Instance applies, or
    None (a no-op) when no concept is named, the registry does not declare it
    (``concept`` is None), or the mint fails: ``place_concept_instance`` of
    ``concept_id`` with its declared default params and a freshly minted id
    (CONCEPTS.md §6). Rust ``symbols_host::place_concept_instance_ops``."""
    from document.artboard import generate_element_id
    if not concept_id or concept is None:
        return None
    ids = _mint_ids(doc, 1, mint or generate_element_id)
    if ids is None:
        return None
    return [{"op": "place_concept_instance", "concept_id": concept_id,
             "params": concept_default_params(concept), "elem_id": ids[0]}]


def concept_param_value(value) -> float | None:
    """A committed concept-param value as a finite number: a number, or a
    string that is exactly a decimal number; anything else None. Mirrors Rust
    ``symbols_host::concept_param_value`` and Swift
    ``ConceptsPanel.paramValue``."""
    import math
    import re
    if isinstance(value, bool):
        return None
    if isinstance(value, (int, float)):
        v = float(value)
    elif isinstance(value, str) and re.fullmatch(r"[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?", value):
        v = float(value)
    else:
        return None
    return v if math.isfinite(v) else None


def set_concept_param_ops(doc: Document, name, value) -> list[dict] | None:
    """The one value-in-op op a Concepts-panel parameter field's commit
    applies, or None (a no-op) unless ``name`` is a string, ``value`` is a
    finite number (:func:`concept_param_value`) and exactly one generated
    instance is selected: ``set_concept_param`` of its path (CONCEPTS.md §6.4).
    Rust ``symbols_host::set_concept_param_ops``."""
    from geometry.element import GeneratedElem
    v = concept_param_value(value)
    if not isinstance(name, str) or v is None or len(doc.selection) != 1:
        return None
    path = next(iter(doc.selection)).path
    try:
        elem = doc.get_element(path)
    except (ValueError, IndexError, KeyError):
        return None
    if not isinstance(elem, GeneratedElem):
        return None
    return [{"op": "set_concept_param", "path": list(path), "name": name, "value": v}]


def make_instance_ops(doc: Document, offset: float,
                      mint: Callable[[], str] | None = None) -> list[dict] | None:
    """The two value-in-op ops Object > Make Instance applies, or None (a
    no-op) unless exactly ONE whole element is selected or the mint fails.

    Make Instance is an OFFSET REFERENCE (SYMBOLS.md: "offset like Make
    Instance"), never Make Symbol: ``create_reference`` to the selected
    element with two freshly minted ids, then ``move_selection`` by
    ``offset``. The ids are minted HERE, before the ops (value-in-op), each
    retried against every id already in the document. Mirrors Rust
    ``menu_native::make_instance_ops``.
    """
    from document.artboard import generate_element_id
    mint = mint or generate_element_id
    if len(doc.selection) != 1:
        return None
    es = next(iter(doc.selection))
    if not isinstance(es.kind, _SelectionAll):
        return None
    ids = _mint_ids(doc, 2, mint)
    if ids is None:
        return None
    return [
        {"op": "create_reference", "target_path": list(es.path),
         "target_id": ids[0], "ref_id": ids[1]},
        {"op": "move_selection", "dx": offset, "dy": offset},
    ]


def _insert_element_at(doc: Document, path: ElementPath, elem: Element) -> Document:
    """``doc`` with ``elem`` inserted so that it sits at ``path``. Mirrors Rust
    ``Document::insert_element_at``."""
    if not path:
        return doc
    if len(path) == 1:
        return replace(doc, layers=doc.layers[:path[0]] + (elem,) + doc.layers[path[0]:])
    parent_path, i = path[:-1], path[-1]
    parent = doc.get_element(parent_path)
    return doc.replace_element(parent_path, replace(
        parent, children=parent.children[:i] + (elem,) + parent.children[i:]))


def _shift_path_for_insertion(path: ElementPath,
                              inserted_at: ElementPath) -> ElementPath:
    """``path`` rewritten for an element having been inserted at
    ``inserted_at``. Only the slot the insertion happened in can move: a path
    is affected when it shares the insertion's parent prefix AND sits at or
    after its index, and the subtree below that component moves intact.
    ``copy_selection`` is where a stale path bit (section 19): it recorded a
    copy path and then inserted below it, so the path came to name the
    source. Mirrors Rust ``shift_path_for_insertion``."""
    depth = len(inserted_at) - 1
    if depth < 0 or len(path) <= depth or path[:depth] != inserted_at[:depth]:
        return path
    if path[depth] >= inserted_at[depth]:
        return path[:depth] + (path[depth] + 1,) + path[depth + 1:]
    return path


def _accumulated_transform(doc, path, include_own: bool = True
                          ) -> Transform | None:
    """The combined transform mapping ``path``'s LOCAL space to DOCUMENT
    space: the element's own transform with every ancestor (group / layer)
    transform applied outward, layer last.

    ``include_own=False`` stops at the element's PARENT — the space a move
    that rides on the element's own ``transform`` is already expressed in
    (see :func:`_moves_in_parent_space`).

    Mirrors the chain ``canvas.selection_handle_rects`` and the reference
    interpreter's ``_element_evaluated_bbox`` walk, so a delta converted
    here and a bbox measured there agree about what document space is.
    Returns ``None`` when nothing on the path carries a transform (the
    common case) or when ``path`` does not resolve. Duck-typed: a
    container exposes ``children``.
    """
    if not path:
        return None
    layers = getattr(doc, "layers", None)
    if layers is None:
        return None
    try:
        node = layers[path[0]]
    except (IndexError, TypeError):
        return None
    from geometry.element import TransformedElem
    ancestors = []  # outermost (layer) first
    if len(path) > 1:
        ancestors.append(getattr(node, "transform", None))
        for idx in path[1:-1]:
            if isinstance(node, TransformedElem):
                if idx != 0:
                    return None
                ancestors.append(node.matrix)
                node = node.child
                ancestors.append(getattr(node, "transform", None))
                continue
            children = getattr(node, "children", None)
            if children is None:
                return None
            try:
                node = children[idx]
            except (IndexError, TypeError):
                return None
            ancestors.append(getattr(node, "transform", None))
        if isinstance(node, TransformedElem):
            if path[-1] != 0:
                return None
            ancestors.append(node.matrix)
            node = node.child
        else:
            children = getattr(node, "children", None)
            if children is None:
                return None
            try:
                node = children[path[-1]]
            except (IndexError, TypeError):
                return None
    # Innermost first, then each ancestor outward — the painter's CTM.
    own = getattr(node, "transform", None) if include_own else None
    chain = [own] + list(reversed(ancestors))
    combined: Transform | None = None
    for t in chain:
        if t is None:
            continue
        combined = t if combined is None else t.multiply(combined)
    return combined


def _moves_in_parent_space(elem, kind) -> bool:
    """True when :func:`move_control_points` implements this move by
    translating the element's OWN ``transform`` rather than its local
    control points.

    A live element with no coordinates of its own (``moves_by_its_transform``)
    is moved whole by adding the delta to its transform's ``e``/``f``. That lands the element in
    its PARENT's space already, so the element's own transform must be left
    OUT of the conversion — while every ancestor's is still applied.
    Converting it by the full chain moves it along its own rotated
    axes: the exact defect this repair exists to remove, reintroduced one
    level down. The mover moves one whole for ``all`` AND for its
    four bbox corners ``partial([0, 1, 2, 3])``, so the predicate reads the
    element's own control-point count, as in both active ports.
    """
    from geometry.element import control_point_count, moves_by_its_transform
    return (moves_by_its_transform(elem)
            and selection_kind_is_all(kind, control_point_count(elem)))


def _document_delta_to_local(doc, path, dx: float, dy: float,
                             elem=None, kind=None) -> tuple[float, float]:
    """Map a DOCUMENT-space delta to ``path``'s LOCAL space.

    With ``M`` the linear part of the accumulated transform, a local move
    of ``v`` displaces the rendered element by ``M @ v``; so to displace
    it by ``(dx, dy)`` the local move is ``M^-1 @ (dx, dy)``. Only the
    LINEAR part participates — a translation component moves points, not
    the vectors between them, so it must not be added to a delta.

    Returns the delta unchanged when there is no transform (so the
    untransformed path is bit-for-bit what it always was) and when the
    matrix is SINGULAR: a degenerate transform collapses the element onto
    a line or a point, where no local delta can produce an arbitrary
    document-space displacement. Leaving the delta alone there preserves
    the long-standing behaviour rather than inventing one, and is stated
    here because it is a choice, not an oversight.
    """
    combined = _accumulated_transform(
        doc, path, include_own=not _moves_in_parent_space(elem, kind))
    if combined is None:
        return (dx, dy)
    inv = combined.inverse()
    if inv is None:
        return (dx, dy)
    return (inv.a * dx + inv.c * dy, inv.b * dx + inv.d * dy)


def element_moved_on_page(doc, path, dx: float, dy: float):
    """The element at ``path``, moved by (dx, dy) on the PAGE, or ``None`` when
    the path does not resolve: the offset is turned back through every
    ancestor, then through the element's own transform. A frame with no inverse
    leaves it as it is. Mirrors the Rust ``element_moved_on_page``.
    """
    from geometry.element import translate_element

    elem = doc.get_element_opt(tuple(path))
    if elem is None:
        return None
    frame = _accumulated_transform(doc, path, include_own=False)
    inv = frame.inverse() if frame is not None else None
    if inv is not None:
        dx, dy = inv.a * dx + inv.c * dy, inv.b * dx + inv.d * dy
    return translate_element(elem, dx, dy)


class Controller:
    """Mediates between user actions and the document model."""

    def __init__(self, model: Model = None):
        self._model = model or Model()

    @property
    def model(self) -> Model:
        return self._model

    @property
    def document(self) -> Document:
        return self._model.document

    def set_document(self, document: Document) -> None:
        """Replace the entire document — the general undoable mutator used by
        tool/effect handlers (they wrap an action in begin_txn/with_txn, so this
        joins that transaction; standalone it self-brackets). Routes through
        ``edit_document`` (OP_LOG.md Increment 1). Selection-only writes use the
        ``select_*`` / ``set_selection`` methods (non-undoable)."""
        self._model.edit_document(document)

    def set_filename(self, filename: str) -> None:
        """Update the filename."""
        self._model.filename = filename

    def add_layer(self, layer: Layer) -> None:
        """Append a layer to the document."""
        self._model.edit_document(replace(
            self._model.document,
            layers=self._model.document.layers + (layer,),
        ))

    def remove_layer(self, index: int) -> None:
        """Remove the layer at the given index."""
        from document.op_apply import PathRemap, _remap_selection_and_layer
        doc = self._model.document
        layers = list(doc.layers)
        actual_idx = index if index >= 0 else len(layers) + index
        del layers[index]
        remap = PathRemap.delete((actual_idx,))
        new_doc, remap = _remap_selection_and_layer(
            doc, replace(doc, layers=tuple(layers)), remap
        )
        self._model.edit_document_with_remap(new_doc, remap)

    def add_element(self, element: Element) -> None:
        """Append ``element`` to the current editing target and
        select the new element. In content-mode (the default), the
        element is appended to the selected layer. In mask-editing
        mode (OPACITY.md §Preview interactions) the element is
        appended to the masked element's mask subtree instead —
        mask-mode falls back to the layer path when the mask
        subtree isn't a Group (shouldn't happen with masks created
        via ``make_mask_on_selection``, but protects against
        externally-built masks).
        """
        # Mask-mode: append to the mask subtree and bail on success.
        # On any "can't route here" failure we fall through to the
        # content path so the user's stroke isn't lost.
        target = getattr(self._model, "editing_target", None)
        if target is not None and target.is_mask:
            if self._add_element_to_mask(element, target.mask_path):
                return
        doc = self._model.document
        if not doc.layers:
            return
        idx = min(max(0, doc.selected_layer), len(doc.layers) - 1)
        layer = doc.layers[idx]
        child_idx = len(layer.children)
        new_layer = replace(layer, children=layer.children + (element,))
        new_layers = doc.layers[:idx] + (new_layer,) + doc.layers[idx + 1:]
        es = ElementSelection.all((idx, child_idx))
        self._model.edit_document(replace(doc, layers=new_layers,
                                       selected_layer=idx,
                                       selection=frozenset({es})))

    def set_character_attribute(self, path: ElementPath, char_start: int,
                                char_end: int, attribute: str,
                                value: str) -> None:
        """TSPAN.md's character-attribute write on the text element at
        ``path`` over ``[char_start, char_end)``: split_range, set the
        attribute on every targeted tspan, omit an override equal to the
        element's own value (identity omission), then merge adjacent equal
        tspans. ``font_family`` / ``font_size`` / ``font_weight`` /
        ``font_style`` are supported; any other name is ignored. A no-op when
        the target is not a Text or TextPath, or the range is out of bounds.
        Mirrors Rust ``Controller::set_character_attribute``."""
        from geometry.element import Text, TextPath
        from geometry.tspan import merge, split_range
        doc = self._model.document
        try:
            elem = doc.get_element(tuple(path))
        except (IndexError, KeyError, TypeError, AttributeError):
            return
        if not isinstance(elem, (Text, TextPath)):
            return
        try:
            tspans, first, last = split_range(list(elem.tspans), char_start, char_end)
        except ValueError:
            return
        if first is not None and last is not None:
            for i in range(first, last + 1):
                if not tspans[i].content:
                    continue  # a paragraph's marker inside the range
                ts = _tspan_with_attribute(tspans[i], attribute, value)
                tspans[i] = _tspan_omit_identity(ts, elem, attribute)
        new_elem = replace(elem, tspans=tuple(merge(tspans)))
        self._model.edit_document(doc.replace_element(tuple(path), new_elem))

    def assign_id(self, path: ElementPath, id: str) -> None:
        """Stamp a stable ``id`` onto the element at ``path`` — the lazy
        assign-on-create primitive (REFERENCE_GRAPH.md §4). The id is
        minted by the initiator and carried in the operation payload,
        never minted here, so every app applies the identical value. A
        no-op when the path is invalid. The caller owns identity: this
        overwrites any existing id (re-identification is the initiator's
        responsibility; reference remapping arrives with the graph).

        Mirrors ``add_element``: produces a new document and sets it
        directly, with no internal snapshot.
        """
        doc = self._model.document
        try:
            elem = doc.get_element(path)
        except (ValueError, IndexError, KeyError):
            return
        new_elem = replace(elem, id=id)
        self._model.edit_document(doc.replace_element(path, new_elem))

    def create_reference(self, target_path: ElementPath, target_id: str,
                         ref_id: str) -> None:
        """Create a by-id reference to the element at ``target_path``
        (REFERENCE_GRAPH.md §4). Assign-on-create: stamp ``target_id``
        onto the target *iff* it has no id yet (the lazy-mint trigger);
        if it already has one, that id names the edge and ``target_id``
        is ignored. A new ``ReferenceElem`` (its own id = ``ref_id``) is
        then appended via the regular ``add_element`` path. Both ids are
        minted by the initiator and carried in the op payload — never
        minted here — so every app applies identical values. No-op on an
        invalid path. Mirrors the Rust ``Controller::create_reference``.
        """
        from geometry.element import ReferenceElem
        doc = self._model.document
        try:
            target = doc.get_element(target_path)
        except (ValueError, IndexError, KeyError):
            return
        if target.id is not None:
            resolved_id = target.id
        else:
            resolved_id = target_id
            self._model.edit_document(doc.replace_element(
                target_path, replace(target, id=target_id)))
        reference = ReferenceElem(target=resolved_id, id=ref_id)
        self.add_element(reference)

    # ── Symbols P2 — operations (SYMBOLS.md §7) ──────────────────
    # Value-in-op: every id is minted by the initiator/UI and carried in the
    # op payload, never minted inside the Controller (same rule as
    # create_reference / assign_id), so all apps apply identical values. Each
    # produces a new document and sets it directly — no internal snapshot;
    # the caller owns undo.

    def make_symbol(self, path: ElementPath, master_id: str,
                    ref_id: str) -> None:
        """Make Symbol (promote): move the element at ``path`` into
        ``doc.symbols`` as a master and leave a ``ReferenceElem`` instance in
        its place (SYMBOLS.md §7, Fork S6 — the dual of Detach).
        Assign-on-create: if the element already has an ``id``, that id is KEPT
        as the master key and ``master_id`` is ignored (mirrors
        create_reference's target rule); otherwise ``master_id`` is stamped.
        The instance carries ``id = ref_id`` and targets the master id. Net:
        the master lives off-canvas in ``symbols``, an instance sits where the
        element was, so the canvas looks unchanged (the instance resolves to
        the master geometry). No-op on an invalid path. Mirrors the Rust
        ``Controller::make_symbol``.
        """
        from geometry.element import ReferenceElem
        doc = self._model.document
        try:
            target = doc.get_element(path)
        except (ValueError, IndexError, KeyError):
            return
        # Resolve the master id: keep the element's own id if it has one,
        # else stamp the carried master_id (assign-on-create).
        resolved_id = target.id if target.id is not None else master_id
        # The master carries the resolved id.
        master = replace(target, id=resolved_id)
        # The in-place instance targets the master id, with its own ref_id.
        reference = ReferenceElem(target=resolved_id, id=ref_id)
        # Replace the element in place with the instance, then push the master
        # into the off-canvas store. The target subtree moved off-canvas, so any
        # open focus on path or its descendants closes cleanly.
        from document.op_apply import PathRemap
        new_doc = doc.replace_element(path, reference)
        self._model.edit_document_with_remap(
            replace(new_doc, symbols=new_doc.symbols + (master,)),
            PathRemap.clear_subtree(tuple(path)),
        )

    def place_instance(self, master_id: str, ref_id: str) -> None:
        """Place Instance: append a ``ReferenceElem`` targeting an existing
        master (``master_id``) to the active layer via ``add_element`` (which
        auto-selects it) — exactly like create_reference's final step
        (SYMBOLS.md §7). No offset: placement offset is a UI concern. It is
        fine if ``master_id`` does not currently exist; the instance simply
        renders empty until the master appears (dangling is already handled by
        the resolver). The instance carries ``id = ref_id``, minted by the
        initiator. Mirrors the Rust ``Controller::place_instance``.
        """
        from geometry.element import ReferenceElem
        self.add_element(ReferenceElem(target=master_id, id=ref_id))

    def place_concept_instance(
        self, concept_id: str, params: dict, elem_id: str
    ) -> None:
        """Place a generated instance of ``concept_id`` (with the given default
        ``params``) on the active layer via ``add_element`` (auto-selects). The
        element carries ``id = elem_id``, minted by the initiator. Mirrors the
        Rust ``Controller::place_concept_instance``.
        """
        from geometry.element import GeneratedElem
        self.add_element(
            GeneratedElem(concept_id=concept_id, params=params, id=elem_id)
        )

    def set_concept_param(self, path: ElementPath, name: str,
                          value: float) -> None:
        """Set one parameter on the ``GeneratedElem`` at ``path`` to ``value``
        so the concept instance re-generates its geometry live (CONCEPTS.md
        §6.4 — "tune the same parameters without redoing anything").
        Value-in-op: the new value is carried in the payload. No-op when
        ``path`` is invalid or the element there is not a generated instance.
        Mirrors the Rust ``Controller::set_concept_param``.
        """
        from geometry.element import GeneratedElem
        doc = self._model.document
        try:
            elem = doc.get_element(path)
        except (ValueError, IndexError, KeyError):
            return
        if not isinstance(elem, GeneratedElem):
            return
        new_params = dict(elem.params)
        new_params[name] = value
        new_elem = replace(elem, params=new_params)
        self._model.edit_document(doc.replace_element(path, new_elem))

    def apply_concept_operation(self, path: ElementPath, changes: dict) -> None:
        """Apply a concept operation's RESOLVED changes to the ``GeneratedElem``
        at ``path`` (CONCEPTS.md §9): merge each ``name -> value`` of ``changes``
        into the instance's params (a multi-param generalization of
        ``set_concept_param``) so it re-generates its geometry live. ``changes``
        is the production-resolved effect of an operation (value-in-op), so this
        performs NO expression evaluation — it just writes the values. No-op when
        ``path`` is invalid, the element there is not a generated instance, or
        ``changes`` is empty / not a dict. Mirrors the Rust
        ``Controller::apply_concept_operation``.
        """
        from geometry.element import GeneratedElem
        if not isinstance(changes, dict) or not changes:
            return
        doc = self._model.document
        try:
            elem = doc.get_element(path)
        except (ValueError, IndexError, KeyError):
            return
        if not isinstance(elem, GeneratedElem):
            return
        new_params = dict(elem.params)
        for name, value in changes.items():
            new_params[name] = value
        new_elem = replace(elem, params=new_params)
        self._model.edit_document(doc.replace_element(path, new_elem))

    def promote_to_concept(self, path: ElementPath, concept_id: str,
                           params: dict, transform: "Transform") -> None:
        """Promote the raw element at ``path`` to a live ``GeneratedElem`` of
        ``concept_id`` with the fitted ``params`` and placement ``transform``
        (CONCEPTS.md §10 — the fitter / ``promote``). The recovered params + the
        origin-centered generator + the placement transform re-render the same
        geometry the raw element drew. The original element's identity (id, name,
        opacity, locked, visibility, blend mode, mask) is PRESERVED; only the
        placement ``transform`` is (re)set. Every operand is value-in-op — the
        detection already happened at production time — so this just builds the
        element. No-op if ``path`` is missing. Mirrors the Rust
        ``Controller::promote_to_concept``.
        """
        from geometry.element import GeneratedElem, Visibility, BlendMode
        doc = self._model.document
        try:
            existing = doc.get_element(path)
        except (ValueError, IndexError, KeyError):
            return
        if existing is None:
            return
        # Preserve the raw element's identity (its common props); (re)set only
        # the placement transform. Generated stores common props flat, so read
        # them off the existing element with sensible defaults for kinds that do
        # not carry a given field.
        generated = GeneratedElem(
            concept_id=concept_id,
            params=dict(params) if isinstance(params, dict) else {},
            id=getattr(existing, "id", None),
            name=getattr(existing, "name", None),
            opacity=getattr(existing, "opacity", 1.0),
            transform=transform,
            locked=getattr(existing, "locked", False),
            visibility=getattr(existing, "visibility", Visibility.PREVIEW),
            blend_mode=getattr(existing, "blend_mode", BlendMode.NORMAL),
            mask=getattr(existing, "mask", None),
            # A promote re-describes the shape, it does not repaint it.
            fill=getattr(existing, "fill", None),
            stroke=getattr(existing, "stroke", None),
        )
        self._model.edit_document(doc.replace_element(path, generated))

    def detach(self, path: ElementPath) -> None:
        """Detach (break the link / expand): replace the ``ReferenceElem``
        instance at ``path`` with an INDEPENDENT copy of its resolved target
        (SYMBOLS.md §7, Fork S6 — the inverse of Make Symbol). The target id is
        resolved by a pure lookup over ALL id-bearing elements
        (``doc.symbols`` AND ``layers``; deterministic, no entropy). The copy
        is born id-less (``clear_ids``, per the duplication rule) and wears
        what the instance did (``ReferenceElem.detached``). The master and every other
        instance are untouched, and nothing is minted. No-op when the path is
        invalid, not a reference, or the target is unresolvable. Mirrors the
        Rust ``Controller::detach``.
        """
        from geometry.element import ReferenceElem
        doc = self._model.document
        try:
            elem = doc.get_element(path)
        except (ValueError, IndexError, KeyError):
            return
        # Must be a reference instance.
        if not isinstance(elem, ReferenceElem):
            return
        # An independent copy of what the instance draws, born id-less.
        from geometry.live import DocResolver
        copy = elem.detached(DocResolver(doc))
        if copy is None:
            return
        self._model.edit_document(doc.replace_element(path, clear_ids(copy)))

    def set_instance_transform(self, path: ElementPath,
                               transform: Transform) -> None:
        """Set the instance transform of the ``ReferenceElem`` at ``path``
        (Symbols P4, SYMBOLS.md §4 / Fork F2). Value-in-op: the ``transform``
        is carried in the payload (not minted), letting an instance be mirrored
        / scaled relative to its master. This is the instance transform,
        distinct from the render CTM (``transform`` / common.transform); the
        render composition is CTM ∘ instance transform. No-op when ``path`` is
        invalid or the element there is not a reference. Mirrors the Rust
        ``Controller::set_instance_transform``.
        """
        from geometry.element import ReferenceElem
        doc = self._model.document
        try:
            elem = doc.get_element(path)
        except (ValueError, IndexError, KeyError):
            return
        if not isinstance(elem, ReferenceElem):
            return
        # Rebuild the reference with the instance transform set, preserving the
        # target, paint overrides, and the render CTM.
        new_elem = replace(elem, instance_transform=transform)
        self._model.edit_document(doc.replace_element(path, new_elem))

    def redefine(self, master_id: str, path: ElementPath,
                 ref_id: str) -> None:
        """Redefine: replace the master with id ``master_id`` in
        ``doc.symbols`` with a clone of the element at ``path`` (re-id the
        clone to ``master_id``), then replace the element at ``path`` in place
        with a ``ReferenceElem`` instance (``id = ref_id``, targeting
        ``master_id``) — the selection becomes an instance of the redefined
        master (SYMBOLS.md §7, Fork S2). All other instances of ``master_id``
        re-resolve to the new definition on the next paint. No-op when
        ``master_id`` is not in ``symbols`` or ``path`` is invalid. Mirrors the
        Rust ``Controller::redefine``.
        """
        from geometry.element import ReferenceElem
        doc = self._model.document
        # The master must already exist.
        master_idx = next(
            (i for i, m in enumerate(doc.symbols)
             if getattr(m, "id", None) == master_id),
            None)
        if master_idx is None:
            return
        try:
            source = doc.get_element(path)
        except (ValueError, IndexError, KeyError):
            return

        # New master = clone of the selection, re-id'd to master_id.
        new_master = replace(source, id=master_id)
        # The selection becomes an instance of the redefined master.
        reference = ReferenceElem(target=master_id, id=ref_id)
        new_doc = doc.replace_element(path, reference)
        new_symbols = (new_doc.symbols[:master_idx] + (new_master,)
                       + new_doc.symbols[master_idx + 1:])
        self._model.edit_document(replace(new_doc, symbols=new_symbols))

    def duplicate_symbol(self, master_id: str, new_id: str, name: str | None) -> None:
        """Duplicate Symbol: a copy of the master ``master_id`` right after it
        in ``doc.symbols`` (SYMBOLS.md §7), under the carried ``new_id`` and
        ``name`` (none for an empty one), with no other id in it. No-op when no
        master carries ``master_id``. Mirrors the Rust
        ``Controller::duplicate_symbol``.
        """
        doc = self._model.document
        idx = next((i for i, m in enumerate(doc.symbols) if getattr(m, "id", None) == master_id), None)
        if idx is None:
            return
        copy = replace(clear_ids(doc.symbols[idx]), id=new_id, name=name or None)
        self._model.edit_document(replace(
            doc, symbols=doc.symbols[:idx + 1] + (copy,) + doc.symbols[idx + 1:]))

    def delete_symbol(self, master_id: str) -> None:
        """Delete Symbol: remove the master whose ``id == master_id`` from
        ``doc.symbols`` (SYMBOLS.md §7). No-op when no master carries that id.
        The instances (``ReferenceElem``s targeting ``master_id``) are left
        untouched — they simply become dangling and resolve to empty until the
        master returns (recoverable via undo, since the caller owns the
        snapshot). The Symbols-panel confirm-before-delete warning is a UI
        concern, not part of this op. Mirrors the Rust
        ``Controller::delete_symbol``.
        """
        doc = self._model.document
        idx = next(
            (i for i, m in enumerate(doc.symbols)
             if getattr(m, "id", None) == master_id),
            None)
        if idx is None:
            return
        new_symbols = doc.symbols[:idx] + doc.symbols[idx + 1:]
        self._model.edit_document(replace(doc, symbols=new_symbols))

    def _add_element_to_mask(self, element: Element,
                              path: tuple[int, ...]) -> bool:
        """Append ``element`` to the mask subtree of the element at
        ``path``. Returns ``True`` on success, ``False`` when the
        target has no mask or the subtree root isn't a ``Group``.
        """
        from geometry.element import Group, with_mask
        doc = self._model.document
        try:
            target = doc.get_element(path)
        except (IndexError, KeyError):
            return False
        mask = getattr(target, "mask", None)
        if mask is None:
            return False
        if not isinstance(mask.subtree, Group):
            return False
        new_group = replace(
            mask.subtree,
            children=mask.subtree.children + (element,),
        )
        new_mask = replace(mask, subtree=new_group)
        new_target = with_mask(target, new_mask)
        new_doc = doc.replace_element(path, new_target)
        # No canonical "inside a mask" path — select the mask-target
        # element itself after the add.
        es = ElementSelection.all(path)
        self._model.edit_document(replace(new_doc, selection=frozenset({es})))
        return True

    @staticmethod
    def _toggle_selection(current: Selection, new: Selection) -> Selection:
        """XOR two selections per element.

        - Elements appearing in only one input pass through unchanged.
        - Two ``.all`` selections cancel out — this is the
          element-level deselect gesture (shift-click an already-fully-
          selected element).
        - Two ``.partial`` selections XOR their CP sets. If the result
          is empty the element stays selected as ``.partial(empty)`` —
          "element selected, no individual CPs highlighted" — rather
          than being dropped.
        - Mixed ``.all``/``.partial`` collapses to ``.all`` (preserving
          the pre-refactor behavior for this rare case).
        """
        # D6: CURRENT in its own order, so survivors keep their place, and the
        # shared paths resolve where they stand; then NEW in its own order,
        # appended behind. The order of Rust's `toggle_selection` (XOR).
        current_by_path = {es.path: es for es in current}
        new_by_path = {es.path: es for es in new}
        result: list[ElementSelection] = []
        for es in current:
            nw = new_by_path.get(es.path)
            if nw is None:
                result.append(es)
                continue
            cur, nk = es.kind, nw.kind
            if isinstance(cur, _SelectionAll) and isinstance(nk, _SelectionAll):
                # Cancel out — element drops out of selection.
                continue
            if isinstance(cur, _SelectionPartial) and isinstance(nk, _SelectionPartial):
                # Keep the element even when the XOR is empty.
                result.append(ElementSelection(
                    path=es.path, kind=_SelectionPartial(cur.cps.symmetric_difference(nk.cps))))
            else:
                # Mixed All/Partial — keep `.all`.
                result.append(ElementSelection.all(es.path))
        for es in new:
            if es.path not in current_by_path:
                result.append(es)
        return Selection(result)

    # ------------------------------------------------------------------
    # Private helpers for selection
    # ------------------------------------------------------------------

    @staticmethod
    def _compose_frame(outer: Transform | None,
                       inner: Transform | None) -> Transform | None:
        if outer is None:
            return inner
        if inner is None:
            return outer
        return outer.multiply(inner)

    @classmethod
    def _selectable_unit_hits(
        cls,
        elem: Element,
        ancestor_vis: Visibility,
        parent_frame: Transform | None,
        predicate: Callable[[Element, Transform | None], bool],
    ) -> bool:
        """Whether a free, visible leaf of this unit is hit: one rule for a group,
        a layer in a layer, a TransformedElem wrapper and a leaf (row 856).

        A locked or hidden element never answers for its unit, and a lock binds
        what is inside it (transcripts/LAYER_STRUCTURE.md section 13). The band
        ASKS about members and ANSWERS with the unit alone (section 16.4), so
        the caller adds one path."""
        if elem.locked:
            return False
        vis = min(ancestor_vis, elem.visibility, key=lambda v: v.value)
        if vis == Visibility.INVISIBLE:
            return False
        if isinstance(elem, Group):
            child_frame = cls._compose_frame(parent_frame, elem.transform)
            return any(
                cls._selectable_unit_hits(gc, vis, child_frame, predicate)
                for gc in elem.children
            )
        if isinstance(elem, TransformedElem):
            if not elem.scale_strokes and elem.matrix.inverse() is None:
                # The matrix is in the coordinates: ask the shape it draws. What
                # has no coordinates of its own maps to itself again, without
                # end; the hit test resolves it.
                from geometry.transformed import keeps_its_operation, map_element_geometry
                if keeps_its_operation(elem.child):
                    return (not elem.child.locked and elem.child.visibility != Visibility.INVISIBLE
                            and predicate(elem, parent_frame))
                return cls._selectable_unit_hits(
                    map_element_geometry(elem.child, elem.matrix), vis,
                    cls._compose_frame(parent_frame, elem.transform), predicate)
            wrapper_frame = cls._compose_frame(elem.transform, elem.matrix)
            child_frame = cls._compose_frame(parent_frame, wrapper_frame)
            return cls._selectable_unit_hits(elem.child, vis, child_frame, predicate)
        return predicate(elem, parent_frame)

    def _select_flat(self, predicate: Callable[[Element, Transform | None], bool],
                     *, extend: bool = False,
                     root: ElementPath | None = None) -> None:
        """The units are the direct children of each layer.

        A group or transformed wrapper holding at least one free, visible hit,
        at any depth, is selected ALONE (section 16.4; ``_selectable_unit_hits``).
        Parameterized by *predicate*, which receives an
        element and its parent frame (mapping parent space to document space)."""
        doc = self._model.document
        if root:
            self._select_flat_in(doc, tuple(root), predicate, extend)
            return
        entries: list[ElementSelection] = []
        for li, layer in enumerate(doc.layers):
            if (doc.effective_locked((li,))
                    or layer.visibility == Visibility.INVISIBLE):
                continue
            layer_frame = layer.transform
            for ci, child in enumerate(layer.children):
                if doc.effective_locked((li, ci)):
                    continue
                if self._selectable_unit_hits(child, layer.visibility, layer_frame, predicate):
                    entries.append(ElementSelection.all((li, ci)))
        new_sel = frozenset(entries)
        if extend:
            new_sel = self._toggle_selection(doc.selection, new_sel)
        # Selection-only: a non-undoable write (OP_LOG.md §7/§8).
        self._model.set_document_unbracketed(replace(doc, selection=new_sel))

    def _select_flat_in(self, doc: Document, root: ElementPath,
                        predicate: Callable[[Element, Transform | None], bool],
                        extend: bool) -> None:
        """The flat walk with the isolation ROOT's children as the units (G11).

        The descent to ``root`` folds visibility, lock, and parent transform;
        a root that does not resolve to a visible, unlocked container selects
        NOTHING, never the layer walk. Each child answers via
        ``_selectable_unit_hits`` (one rule for groups and transformed wrappers)."""
        entries: list[ElementSelection] = []
        node: Element | None = None
        vis = Visibility.PREVIEW
        frame: Transform | None = None
        if all(i >= 0 for i in root) and root[0] < len(doc.layers):
            node = doc.layers[root[0]]
            vis = node.visibility
            frame = node.transform
            for idx in root[1:]:
                if not isinstance(node, Group) or idx >= len(node.children):
                    node = None
                    break
                node = node.children[idx]
                vis = min(vis, node.visibility, key=lambda v: v.value)
                frame = self._compose_frame(frame, node.transform)
        if isinstance(node, Group):
            for ci, child in enumerate(node.children):
                path = root + (ci,)
                if doc.effective_locked(path):
                    continue
                if self._selectable_unit_hits(child, vis, frame, predicate):
                    entries.append(ElementSelection.all(path))
        new_sel = frozenset(entries)
        if extend:
            new_sel = self._toggle_selection(doc.selection, new_sel)
        self._model.set_document_unbracketed(replace(doc, selection=new_sel))

    def _select_recursive(
        self,
        leaf_handler: Callable[
            [ElementPath, Element, Visibility, Transform | None],
            ElementSelection | None,
        ],
        *, extend: bool = False,
    ) -> None:
        """Recursive selection traversal.

        Walks every layer/group tree, composing each ancestor's transform into
        the parent frame. When a non-container element is reached,
        *leaf_handler* is called with ``(path, element, effective_vis, frame)``
        and may return an :class:`ElementSelection` or ``None``.
        """
        doc = self._model.document
        entries: list[ElementSelection] = []

        def _walk(path: ElementPath, elem: Element,
                  ancestor_vis: Visibility,
                  frame: Transform | None) -> None:
            if elem.locked:
                return
            effective = min(ancestor_vis, elem.visibility,
                            key=lambda v: v.value)
            if effective == Visibility.INVISIBLE:
                return
            if isinstance(elem, (Group, Layer)):
                child_frame = self._compose_frame(frame, elem.transform)
                for i, child in enumerate(elem.children):
                    _walk(path + (i,), child, effective, child_frame)
                return
            result = leaf_handler(path, elem, effective, frame)
            if result is not None:
                entries.append(result)

        for li, layer in enumerate(doc.layers):
            _walk((li,), layer, Visibility.PREVIEW, None)

        new_sel = frozenset(entries)
        if extend:
            new_sel = self._toggle_selection(doc.selection, new_sel)
        # Selection-only: a non-undoable write (OP_LOG.md §7/§8).
        self._model.set_document_unbracketed(replace(doc, selection=new_sel))

    # ------------------------------------------------------------------
    # Public selection methods (thin wrappers)
    # ------------------------------------------------------------------

    def select_rect(self, x: float, y: float, width: float, height: float,
                    *, extend: bool = False,
                    root: ElementPath | None = None) -> None:
        """Select all elements whose shape meets the given rectangle.

        A group or transformed wrapper answers alone when any free, visible
        member intersects (section 16.4, row 856). With ``root`` (the
        innermost isolation entry, G11) the units are that container's children;
        a band outside it selects nothing.
        """
        from algorithms.hit_test import element_intersects_polygon
        from geometry.live import DocResolver
        resolver = DocResolver(self._model.document)
        corners = [(x, y), (x + width, y), (x + width, y + height), (x, y + height)]

        def _pred(elem: Element, frame: Transform | None) -> bool:
            if frame is None:
                return element_intersects_rect(elem, x, y, width, height, resolver=resolver)
            inv = frame.inverse()
            if inv is None:
                return False
            poly = [inv.apply_point(px, py) for px, py in corners]
            return element_intersects_polygon(elem, poly, resolver=resolver)

        self._select_flat(_pred, extend=extend, root=root)

    def select_polygon(self, polygon: list[tuple[float, float]], *,
                       extend: bool = False) -> None:
        """Select all elements intersecting the given polygon."""
        from algorithms.hit_test import element_intersects_polygon
        from geometry.live import DocResolver
        resolver = DocResolver(self._model.document)

        def _pred(elem: Element, frame: Transform | None) -> bool:
            if frame is None:
                return element_intersects_polygon(elem, polygon, resolver=resolver)
            inv = frame.inverse()
            if inv is None:
                return False
            poly = [inv.apply_point(px, py) for px, py in polygon]
            return element_intersects_polygon(elem, poly, resolver=resolver)

        self._select_flat(_pred, extend=extend)

    def interior_select_rect(self, x: float, y: float, width: float, height: float,
                          *, extend: bool = False) -> None:
        """Group selection marquee: selects individual elements with all
        control points.  Groups are traversed (not expanded) so elements
        inside groups can be individually selected; a TransformedElem wrapper
        answers by ``_selectable_unit_hits`` (row 879).
        """
        from algorithms.hit_test import element_intersects_polygon
        from geometry.live import DocResolver
        resolver = DocResolver(self._model.document)
        corners = [(x, y), (x + width, y), (x + width, y + height), (x, y + height)]

        def _body_pred(e: Element, frame: Transform | None) -> bool:
            if frame is None:
                return element_intersects_rect(e, x, y, width, height, resolver=resolver)
            inv = frame.inverse()
            if inv is None:
                return False
            poly = [inv.apply_point(px, py) for px, py in corners]
            return element_intersects_polygon(e, poly, resolver=resolver)

        def _leaf(path: ElementPath, elem: Element,
                  vis: Visibility, frame: Transform | None) -> ElementSelection | None:
            hit = (
                self._selectable_unit_hits(elem, vis, frame, _body_pred)
                if isinstance(elem, TransformedElem)
                else _body_pred(elem, frame)
            )
            if hit:
                return ElementSelection.all(path)
            return None
        self._select_recursive(_leaf, extend=extend)

    def partial_select_rect(self, x: float, y: float, width: float, height: float,
                           *, extend: bool = False) -> None:
        """Direct selection marquee: select individual elements and only the
        control points that fall within the rectangle.  Groups are not
        expanded — elements inside groups can be individually selected; a
        TransformedElem wrapper answers by ``_selectable_unit_hits`` (row 879).
        """
        from algorithms.hit_test import element_intersects_polygon
        from geometry.live import DocResolver
        resolver = DocResolver(self._model.document)
        corners = [(x, y), (x + width, y), (x + width, y + height), (x, y + height)]

        def _body_pred(e: Element, frame: Transform | None) -> bool:
            if frame is None:
                return element_intersects_rect(e, x, y, width, height, resolver=resolver)
            inv = frame.inverse()
            if inv is None:
                return False
            poly = [inv.apply_point(px, py) for px, py in corners]
            return element_intersects_polygon(e, poly, resolver=resolver)

        def _leaf(path: ElementPath, elem: Element,
                  vis: Visibility, frame: Transform | None) -> ElementSelection | None:
            is_wrapper = isinstance(elem, TransformedElem)
            body_hit = (
                self._selectable_unit_hits(elem, vis, frame, _body_pred)
                if is_wrapper else _body_pred(elem, frame)
            )
            if is_wrapper and not body_hit:
                return None
            full = self._compose_frame(frame, elem.transform)
            if full is not None and full.inverse() is None:
                return None
            cps = control_points(elem, resolver=resolver)
            hit_cps = [
                i for i, (px, py) in enumerate(cps)
                if point_in_rect(
                    *(full.apply_point(px, py) if full is not None else (px, py)),
                    x, y, width, height,
                )
            ]
            if hit_cps:
                return ElementSelection.partial(path, hit_cps)
            if body_hit:
                # Marquee crosses the body but no CPs. Select the
                # element with an empty CP set -- the Partial Selection
                # tool must not promote "body intersects" to "every CP
                # selected" (which is what `.all` would mean).
                return ElementSelection.partial(path, ())
            return None
        self._select_recursive(_leaf, extend=extend)

    def select_all(self) -> None:
        """Select every unlocked, visible TOP-LEVEL object, a group counting
        as ONE (LAYER_STRUCTURE.md section 16). It never looks inside a
        group, so an empty group, or one whose members are all locked, is
        selected like any other. This used to delegate to ``_select_flat``,
        whose group branch asks about the members, and so dropped both.
        The lock is read down the path (section 13): ``effective_locked`` on
        the child already folds in the layer's own flag. Mirrors the ports'
        ``select_all`` loop."""
        doc = self._model.document
        entries: list[ElementSelection] = []
        for li, layer in enumerate(doc.layers):
            if layer.visibility == Visibility.INVISIBLE:
                continue
            for ci, child in enumerate(layer.children):
                if doc.effective_locked((li, ci)):
                    continue
                child_vis = min(layer.visibility, child.visibility,
                                key=lambda v: v.value)
                if child_vis == Visibility.INVISIBLE:
                    continue
                entries.append(ElementSelection.all((li, ci)))
        # Selection-only: a non-undoable write (OP_LOG.md §7/§8).
        self._model.set_document_unbracketed(
            replace(doc, selection=frozenset(entries)))

    def set_selection(self, selection: Selection) -> None:
        """Set the document selection directly. Selection-only: a non-undoable
        write (OP_LOG.md §7/§8)."""
        self._model.set_document_unbracketed(
            replace(self._model.document, selection=selection))

    def add_to_selection(self, path: ElementPath) -> None:
        """Add ``path`` as a whole entry: shift-click's additive seam. A path
        already selected, in ANY kind, is a no-op, and so is one a selected
        ancestor covers (``Selection.outermost``, at the write). Mirrors Rust
        ``Controller::add_to_selection``."""
        path = tuple(path)
        sel = self._model.document.selection
        # THIS GUARD IS LOAD-BEARING (D6's migration hazard): the selection
        # is an ordered sequence that does not deduplicate, as the ports'
        # arrays do not, so without it a repeat would APPEND a second entry.
        # Measured by mutation 2026-11-09: deleting it reds two controller
        # arms and the corpus's select_all_top_level.
        if any(es.path == path for es in sel):
            return
        self.set_selection(Selection((*sel, ElementSelection.all(path))))

    def toggle_selection(self, path: ElementPath) -> None:
        """Remove the entry on ``path`` if there is one, whatever its kind;
        otherwise add ``path`` as a whole entry. A member of a selected group
        toggles to nothing (``Selection.outermost``, at the write). Mirrors
        Rust ``Controller::toggle_selection`` (JasSwift runs the same body in
        its ``doc.toggle_selection`` effect)."""
        path = tuple(path)
        sel = self._model.document.selection
        existing = [es for es in sel if es.path == path]
        if existing:
            self.set_selection(sel - frozenset(existing))
            return
        self.set_selection(Selection((*sel, ElementSelection.all(path))))

    def select_element(self, path: ElementPath) -> None:
        """Select an element by path.

        If the element's immediate parent is a Group (not a Layer), the
        Group alone is selected (section 20). Otherwise just the element is
        selected. An element whose path is locked cannot be selected.
        """

        if not path:
            raise ValueError("Path must be non-empty")
        doc = self._model.document
        doc.get_element(path)  # a path that names no element raises, as before
        # The lock is read DOWN THE PATH (LOCKINHERIT, LAYER_STRUCTURE.md
        # section 13), as the visibility read below already is, so a click on
        # a child of a locked layer or group selects nothing. Mirrors the
        # ports' `select_element`.
        if doc.effective_locked(path):
            return
        if doc.effective_visibility(path) == Visibility.INVISIBLE:
            return
        if len(path) >= 2:
            parent_path = path[:-1]
            parent = doc.get_element(parent_path)
            if isinstance(parent, Group) and not isinstance(parent, Layer):
                # THE GROUP ALONE (section 20, as in the ports). The group
                # and every member used to be written, the one selection
                # shape no operation reads coherently: copy_selection copied
                # the group, then each member INTO it. Operations reach
                # members through map_paintable / paintable_leaves and the
                # container move arm.
                # Selection-only: non-undoable (OP_LOG.md §7/§8).
                self._model.set_document_unbracketed(
                    replace(doc, selection=frozenset({ElementSelection.all(parent_path)})))
                return
        # Selection-only: non-undoable (OP_LOG.md §7/§8).
        self._model.set_document_unbracketed(
            replace(doc, selection=frozenset({ElementSelection.all(path)}))
        )

    def select_control_point(self, path: ElementPath, index: int) -> None:
        """Select a single control point on an element.

        The given control-point index is marked as selected.
        """
        if not path:
            raise ValueError("Path must be non-empty")
        # Selection-only: non-undoable (OP_LOG.md §7/§8).
        self._model.set_document_unbracketed(replace(
            self._model.document,
            selection=frozenset({ElementSelection.partial(path, [index])}),
        ))

    def move_selection(self, dx: float, dy: float) -> None:
        """Move all selected control points by the DOCUMENT-space delta
        (dx, dy).

        The delta is expressed in document (page) space — the space the
        Properties panel's X/Y fields, the canvas drag and a journaled
        ``move_selection`` op all speak. Control points live in the
        element's LOCAL space, so each element's delta is mapped through
        the inverse of its accumulated transform chain before it reaches
        :func:`move_control_points` (which is local-space by contract and
        is not the site of this correction).

        Without that mapping the page delta is added straight to local
        geometry, so a transformed element travels along its own rotated /
        scaled axes: typing x=100 on a 30-degree rect landed it at 83.74.
        That was the S-3 transform-blind class
        (``transcripts/EDIT_SEMANTICS_FREEZE.md``); this method is the
        cause all of its move symptoms shared.
        """
        from document.together import moves_on_page, settle_copies
        from geometry.element import control_point_count
        doc = self._model.document
        # What moves whole, so a live copy that goes with its original goes no
        # further than it. Mirrors the Rust `move_selection`.
        moves = moves_on_page(doc, [
            (es.path, (dx, dy)) for es in doc.selection
            if (e := doc.get_element_opt(es.path)) is not None
            and selection_kind_is_all(es.kind, control_point_count(e))])
        selected_paths = {es.path for es in doc.selection}
        replacements: list[tuple[ElementPath, Element]] = []
        new_selection = list(doc.selection)
        selection_changed = False
        for i, es in enumerate(doc.selection):
            # AN ANCESTOR IN THE SELECTION COVERS ITS DESCENDANTS (section
            # 16.4). Every entry is read from the pristine `doc` and written
            # back absolutely, so a descendant's write would land on top of
            # its ancestor's and strand it. The ancestor's own entry carries
            # the whole move. Mirrors the Rust and Swift `move_selection`.
            if any(es.path[:k] in selected_paths for k in range(len(es.path))):
                continue
            elem = doc.get_element_opt(es.path)
            if elem is None:
                continue
            ldx, ldy = _document_delta_to_local(
                doc, es.path, dx, dy, elem, es.kind)
            new_elem = settle_copies(move_control_points(elem, es.kind, ldx, ldy), moves)
            replacements.append((es.path, new_elem))
            # A sample that PROMOTES the element (Rect -> Polygon) must carry
            # the control-point selection across the promotion, or the next
            # sample of the same drag addresses indices that no longer mean
            # what they did. Mirrors the Rust `move_selection`.
            kind = remap_cp_selection_after_move(elem, new_elem, es.kind)
            if kind != es.kind:
                new_selection[i] = ElementSelection(path=es.path, kind=kind)
                selection_changed = True
        new_doc = doc.replace_elements(replacements)
        if selection_changed:
            new_doc = replace(new_doc, selection=Selection(new_selection))
        self._model.edit_document(new_doc)

    def simplify_selection(self, precision: float) -> None:
        """Simplify the geometry of each selected Polygon / Path element
        by running the Schneider curve fit
        (:func:`algorithms.simplify.simplify_polyline`) on its vertices.
        Other element kinds are left alone. Used by Object -> Simplify
        and (in future) other refit entry points. ``precision`` is the
        Schneider max-error tolerance in points.

        Polygons are replaced with Paths that carry the refitted CurveTo
        / LineTo commands; existing Paths are re-issued with refitted
        geometry. Selection is preserved.

        Like the other controller mutators (e.g. :meth:`move_selection`)
        this does NOT snapshot internally -- the caller/harness owns the
        undo bracket. It only mutates ``self._model.document``.
        Mirrors ``Controller::simplify_selection`` in
        ``jas_dioxus/src/document/controller.rs``.
        """
        from algorithms.simplify import simplify_polyline

        doc = self._model.document
        if not doc.selection:
            return
        new_doc = doc
        for es in doc.selection:
            elem = new_doc.get_element_opt(es.path)
            if elem is None:
                continue
            if isinstance(elem, Polygon):
                pts = [(p[0], p[1]) for p in elem.points]
                cmds = simplify_polyline(pts, precision, True)
                if not cmds:
                    continue
                new_path = Path(
                    d=tuple(cmds),
                    fill=elem.fill,
                    stroke=elem.stroke,
                    opacity=elem.opacity,
                    transform=elem.transform,
                    locked=elem.locked,
                    visibility=elem.visibility,
                    blend_mode=elem.blend_mode,
                    mask=elem.mask,
                    fill_gradient=elem.fill_gradient,
                    stroke_gradient=elem.stroke_gradient,
                    name=elem.name,
                )
                new_doc = new_doc.replace_element(es.path, new_path)
            elif isinstance(elem, Path):
                # Walk the path command list, splitting at every MoveTo /
                # ClosePath into subpaths of 2D points. Each subpath is
                # refit independently; other command kinds (CurveTo,
                # ArcTo, ...) are passed through as-is.
                new_cmds: list[PathCommand] = []
                buf: list[tuple[float, float]] = []
                state = {"closed": False}

                def flush() -> None:
                    if len(buf) >= 2:
                        new_cmds.extend(
                            simplify_polyline(buf, precision, state["closed"]))
                    buf.clear()
                    state["closed"] = False

                for c in elem.d:
                    if isinstance(c, MoveTo):
                        flush()
                        buf.append((c.x, c.y))
                    elif isinstance(c, LineTo):
                        buf.append((c.x, c.y))
                    elif isinstance(c, ClosePath):
                        state["closed"] = True
                        flush()
                    else:
                        # Already-curved commands stay verbatim; splice
                        # the buffered run before emitting them so refit
                        # and pre-existing curves sit in order.
                        flush()
                        new_cmds.append(c)
                flush()
                if not new_cmds:
                    continue
                new_path = replace(elem, d=tuple(new_cmds))
                new_doc = new_doc.replace_element(es.path, new_path)
        self._model.edit_document(new_doc)

    def copy_selection(self, dx: float, dy: float) -> None:
        """Duplicate selected elements, offset by (dx, dy), leaving originals unchanged."""
        self.copy_selection_of(self._model.document.selection, dx, dy)

    def copy_selection_of(self, source_selection, dx: float, dy: float) -> None:
        """Duplicate ``source_selection``, offset by ``(dx, dy)``, committing a
        single remapped edit so focus paths track every shifted sibling."""
        from document.op_apply import PathRemap
        from geometry.element import Group
        doc = self._model.document
        new_doc = doc
        # Copying always selects the new element as a whole, so the running
        # state is a plain path list that stays rewritable as the document
        # shifts. A wrapped child takes its wrapper with it (matching
        # deletion_target), since a TransformedElem cannot hold a second child.
        copy_paths: list[ElementPath] = []
        inserted_paths: list[ElementPath] = []
        seen_targets: set[ElementPath] = set()
        normalized: list[ElementPath] = []
        for es in source_selection:
            if doc.get_element_opt(es.path) is None:
                continue
            target_path = doc.deletion_target(es.path)
            if target_path in seen_targets:
                continue
            if len(target_path) > 1 and not isinstance(doc.get_element_opt(target_path[:-1]), Group):
                continue
            seen_targets.add(target_path)
            normalized.append(target_path)
        # Sort paths in reverse so insertions don't shift the SOURCE paths
        # still to be walked.
        normalized.sort(reverse=True)
        # A copy goes as a whole, however its source was chosen (SELECTION.md
        # Copy / Alt+drag): moved by es.kind, the first frame of an Alt-drag
        # of some anchors bent the copy and every later one moved all of it.
        whole = selection_all()
        for target_path in normalized:
            elem = doc.get_element_opt(target_path)
            if elem is None:
                continue
            ldx, ldy = _document_delta_to_local(doc, target_path, dx, dy, elem, whole)
            copied = move_control_points(elem, whole, ldx, ldy)
            # A copy must not inherit the source's stable id (no two elements
            # may share an identity); it is born id-less.
            copied = clear_ids(copied)
            new_doc = new_doc.insert_element_after(target_path, copied)
            # The copy is at path with last index incremented by 1
            copy_path = target_path[:-1] + (target_path[-1] + 1,)
            inserted_paths.append(copy_path)
            # This insertion moves every copy path already recorded that sits
            # at or after it under the same parent (section 19); without the
            # rewrite a recorded path comes to name a SOURCE.
            copy_paths = [_shift_path_for_insertion(p, copy_path)
                          for p in copy_paths]
            copy_paths.append(copy_path)
        self._model.edit_document_with_remap(
            replace(new_doc, selection=frozenset(
                ElementSelection.all(p) for p in copy_paths)),
            PathRemap.insert_many(inserted_paths),
        )

    def group_selection(self) -> None:
        """Group the selection into ONE new Group, selected, as one edit.

        Mirrors Rust ``Controller::group_selection`` (the law the frozen app's
        ``menu._group_selection`` predates): a selected path under another
        selected path is dropped (an ancestor carries its children); fewer
        than two roots is a no-op; the group lands at the FRONTMOST root's
        path, each component shifted down by the deletions that land earlier
        in the same container; and the group is a fresh container that never
        wears a member's identity.
        """
        from document.op_apply import PathRemap
        doc = self._model.document
        if not doc.selection:
            return
        if any(doc.get_element_opt(es.path) is None for es in doc.selection):
            return
        paths = sorted({doc.deletion_target(es.path) for es in doc.selection})
        roots = [p for p in paths
                 if not any(q != p and p[:len(q)] == q for q in paths)]
        if len(roots) < 2:
            return
        elements = [doc.get_element_opt(p) for p in roots]
        if any(e is None for e in elements):
            return
        front_target = doc.deletion_target(roots[-1])
        deleted_targets = sorted({doc.deletion_target(p) for p in roots})
        insert_path = list(front_target)
        for k in range(len(front_target)):
            insert_path[k] -= sum(
                1 for d in deleted_targets
                if d != front_target and len(d) == k + 1
                and d[:k] == front_target[:k] and d[k] < front_target[k])
        insert_path = tuple(insert_path)
        new_doc = doc
        deleted_rev: list[ElementPath] = []
        for p in reversed(roots):
            deleted_rev.append(new_doc.deletion_target(p))
            new_doc = new_doc.delete_element(p)
        new_doc = _insert_element_at(new_doc, insert_path, Group(children=tuple(elements)))
        from document.keep_place import keep_place_from_moves
        moves = [(r, insert_path + (j,)) for j, r in enumerate(roots)]
        new_doc = keep_place_from_moves(doc, new_doc, moves)
        remap = PathRemap.wrap_in_group(roots, insert_path[:-1], insert_path[-1], deleted_rev=deleted_rev)
        self._model.edit_document_with_remap(
            replace(new_doc, selection=frozenset({ElementSelection.all(insert_path)})),
            remap,
        )

    def ungroup_selection(self) -> None:
        """Replace each selected Group with its children, which become the
        selection, as one edit: the children land in the group's own parent at its
        index (MENU.md). Mirrors Rust ``Controller::ungroup_selection``.
        """
        from document.op_apply import PathRemap
        doc = self._model.document
        if not doc.selection:
            return
        group_paths = sorted(
            es.path for es in doc.selection
            if isinstance(doc.get_element_opt(es.path), Group)
            and not isinstance(doc.get_element_opt(es.path), Layer))
        if not group_paths:
            return
        # Reverse path order ungroups a descendant before its ancestor; the
        # selection is remapped in the same walk (STATUS-jas item 20).
        from document.keep_place import ancestor_transforms, keep_place
        new_doc = doc
        recorded: list[tuple[int, ...]] = []
        steps: list[PathRemap] = []
        moved: dict[tuple[int, ...], list] = {}
        for gpath in reversed(group_paths):
            if len(gpath) < 2:
                continue
            group = new_doc.get_element_opt(gpath)
            if not isinstance(group, Group):
                continue
            g_anc = ancestor_transforms(new_doc, gpath)
            child_anc = g_anc + ([group.transform] if group.transform is not None else [])
            n = len(group.children)
            target = new_doc.deletion_target(gpath)
            if len(target) < 2:
                continue
            parent, idx = target[:-1], target[-1]
            new_doc = new_doc.delete_element(gpath)
            for j, child in enumerate(group.children):
                new_doc = _insert_element_at(new_doc, parent + (idx + j,), child)
            steps.append(PathRemap.unpack_group(gpath, n, target))
            new_moved: dict[tuple[int, ...], list] = {}
            for p, anc in moved.items():
                if len(p) > len(gpath) and p[:len(gpath)] == gpath:
                    p = parent + (idx + p[len(gpath)],) + p[len(gpath) + 1:]
                elif len(p) > len(parent) and p[:len(parent)] == parent and p[len(parent)] > idx:
                    p = p[:len(parent)] + (p[len(parent)] + n - 1,) + p[len(parent) + 1:]
                new_moved[p] = anc
            for j in range(n):
                landed = parent + (idx + j,)
                if landed not in new_moved:
                    new_moved[landed] = child_anc
            moved = new_moved
            remapped = []
            for p in recorded:
                if len(p) > len(gpath) and p[:len(gpath)] == gpath:
                    p = parent + (idx + p[len(gpath)],) + p[len(gpath) + 1:]
                elif len(p) > len(parent) and p[:len(parent)] == parent and p[len(parent)] > idx:
                    p = p[:len(parent)] + (p[len(parent)] + n - 1,) + p[len(parent) + 1:]
                remapped.append(p)
            recorded = remapped + [parent + (idx + j,) for j in range(n)]
        if not steps:
            return
        new_doc = keep_place(new_doc, moved)
        new_selection = [ElementSelection.all(p) for p in sorted(set(recorded))
                         if new_doc.get_element_opt(p) is not None]
        self._model.edit_document_with_remap(
            replace(new_doc, selection=frozenset(new_selection)),
            PathRemap.sequence(steps),
        )

    def ungroup_all(self) -> None:
        """Flatten every Group that is not locked, where "locked" is INHERITED
        (transcripts/LAYER_STRUCTURE.md section 13): a Group inside a locked
        layer or a locked group is kept, structure included, as one with its
        own flag set is. Clears the selection; one edit, or nothing when no
        group was flattened. A layer in a layer stays, and its groups go.
        Mirrors Rust ``Controller::ungroup_all``.
        """
        from document.keep_place import keep_place
        from document.op_apply import PathRemap
        doc = self._model.document
        changed = False
        steps: list[PathRemap] = []
        moved: dict[tuple[int, ...], list] = {}

        def _collect_steps(children, prefix: ElementPath, ancestor_locked: bool) -> int:
            total = 0
            for i in range(len(children) - 1, -1, -1):
                child = children[i]
                path = prefix + (i,)
                locked = ancestor_locked or child.locked
                if isinstance(child, Group) and not isinstance(child, Layer) and not locked:
                    flat_n = _collect_steps(child.children, path, locked)
                    steps.append(PathRemap.unpack_group(path, flat_n))
                    total += flat_n
                elif isinstance(child, Group):
                    _collect_steps(child.children, path, locked)
                    total += 1
                else:
                    total += 1
            return total

        def _flatten(children, ancestor_locked: bool, old_anc: list,
                     parent_path: tuple[int, ...]) -> tuple:
            nonlocal changed
            result = []
            for child in children:
                locked = ancestor_locked or child.locked
                if isinstance(child, Group) and not isinstance(child, Layer) and not locked:
                    changed = True
                    child_anc = old_anc + ([child.transform] if child.transform is not None else [])
                    for item, item_anc in _flatten_items(child.children, locked, child_anc, parent_path, len(result)):
                        moved[parent_path + (len(result),)] = item_anc
                        result.append(item)
                elif isinstance(child, Group):
                    my_path = parent_path + (len(result),)
                    child_anc = old_anc + ([child.transform] if child.transform is not None else [])
                    result.append(replace(
                        child,
                        children=_flatten(child.children, locked, child_anc, my_path),
                    ))
                else:
                    result.append(child)
            return tuple(result)

        def _flatten_items(children, ancestor_locked: bool, old_anc: list,
                           parent_path: tuple[int, ...], base_idx: int) -> list:
            nonlocal changed
            items = []
            for child in children:
                locked = ancestor_locked or child.locked
                if isinstance(child, Group) and not isinstance(child, Layer) and not locked:
                    changed = True
                    child_anc = old_anc + ([child.transform] if child.transform is not None else [])
                    items.extend(_flatten_items(
                        child.children, locked, child_anc, parent_path, base_idx + len(items)))
                elif isinstance(child, Group):
                    my_path = parent_path + (base_idx + len(items),)
                    child_anc = old_anc + ([child.transform] if child.transform is not None else [])
                    rebuilt = replace(
                        child,
                        children=_flatten(child.children, locked, child_anc, my_path),
                    )
                    items.append((rebuilt, old_anc))
                else:
                    items.append((child, old_anc))
            return items

        for li in range(len(doc.layers) - 1, -1, -1):
            layer = doc.layers[li]
            _collect_steps(layer.children, (li,), layer.locked)
        new_layers = tuple(
            replace(
                layer,
                children=_flatten(
                    layer.children,
                    layer.locked,
                    [layer.transform] if layer.transform is not None else [],
                    (i,),
                ),
            )
            for i, layer in enumerate(doc.layers)
        )
        if not changed:
            return
        new_doc = keep_place(replace(doc, layers=new_layers), moved)
        self._model.edit_document_with_remap(
            replace(new_doc, selection=frozenset()),
            PathRemap.sequence(steps),
        )

    def lock_selection(self) -> None:
        """Lock all selected elements and clear the selection.

        Only each target's OWN flag is set (LOCKMAT, section 13, as in the
        ports): a group's members are locked by inheritance, which
        ``Document.effective_locked`` reads. Stamping the flag onto members
        would survive save and reload, and nothing would ever clear it. The
        selection is cleared because nothing downstream refuses to move a
        locked element.
        """
        doc = self._model.document
        if not doc.selection:
            return
        new_doc = doc
        for es in doc.selection:
            elem = new_doc.get_element_opt(es.path)
            if elem is None:
                continue
            new_doc = new_doc.replace_element(es.path, replace(elem, locked=True))
        self._model.edit_document(replace(new_doc, selection=frozenset()))

    def unlock_all(self) -> None:
        """Unlock every element, a layer's own flag included, and KEEP the
        selection (UNLOCKSEL, ruled 2026-07-29, as in both ports): the edit
        speaks to ``locked`` and preserves the rest. Lock and Hide clear the
        selection because nothing downstream refuses to move a locked
        element; unlocking makes nothing unselectable, so clearing would
        destroy the artist's state for nothing."""
        doc = self._model.document

        def _unlock(elem: Element) -> Element:
            if isinstance(elem, Group):
                elem = replace(elem, children=tuple(_unlock(c) for c in elem.children))
            return replace(elem, locked=False)

        self._model.edit_document(
            replace(doc, layers=tuple(_unlock(layer) for layer in doc.layers)))

    def move_path_handle(self, path: ElementPath, anchor_idx: int,
                         handle_type: str, dx: float, dy: float) -> None:
        """Move a Bezier handle of a path element."""
        doc = self._model.document
        elem = doc.get_element(path)
        if isinstance(elem, Path):
            ldx, ldy = _document_delta_to_local(doc, path, dx, dy)
            new_elem = _move_path_handle(elem, anchor_idx, handle_type, ldx, ldy)
            self._model.edit_document(doc.replace_element(path, new_elem))

    def hide_selection(self) -> None:
        """Set every element in the current selection to
        :class:`Visibility.INVISIBLE` and clear the selection.

        If an element is a Group or Layer, only the container's own
        flag is set — a parent's ``INVISIBLE`` caps every descendant,
        so the effect reaches the whole subtree without rewriting
        every node.
        """

        doc = self._model.document
        if not doc.selection:
            return
        new_doc = doc
        for es in doc.selection:
            elem = new_doc.get_element_opt(es.path)
            if elem is None:
                continue
            hidden = replace(elem, visibility=Visibility.INVISIBLE)
            new_doc = new_doc.replace_element(es.path, hidden)
        self._model.edit_document(replace(new_doc, selection=frozenset()))

    def show_all(self) -> None:
        """Traverse the document, set every element whose own
        visibility is :class:`Visibility.INVISIBLE` back to
        :class:`Visibility.PREVIEW`, and replace the current
        selection with exactly the paths that were shown.

        Elements that are effectively invisible only because an
        ancestor is invisible are *not* individually modified — it
        is the ancestor whose own flag is unset, and that cascades.
        """

        doc = self._model.document
        shown_paths: list[ElementPath] = []

        def _show(elem: Element, path: ElementPath) -> Element:
            new_elem = elem
            if elem.visibility == Visibility.INVISIBLE:
                new_elem = replace(new_elem, visibility=Visibility.PREVIEW)
                shown_paths.append(path)
            if isinstance(new_elem, (Group, Layer)):
                new_children = tuple(
                    _show(c, path + (i,))
                    for i, c in enumerate(new_elem.children)
                )
                new_elem = replace(new_elem, children=new_children)
            return new_elem

        new_layers = tuple(
            _show(layer, (li,)) for li, layer in enumerate(doc.layers)
        )
        new_selection = frozenset(
            ElementSelection.all(p) for p in shown_paths
        )
        self._model.edit_document(replace(
            doc, layers=new_layers, selection=new_selection))

    def _fill_applied(self, fill: Fill | None) -> Document:
        """Pure: return the document with ``fill`` applied to every selected
        element (no write). Mirrors the Rust ``fill_applied``."""
        doc = self._model.document
        new_doc = doc
        for es in doc.selection:
            elem = new_doc.get_element_opt(es.path)
            if elem is None:
                continue
            new_elem = map_paintable(elem, lambda e: _with_fill(e, fill))
            if new_elem is not elem:
                new_doc = new_doc.replace_element(es.path, new_elem)
        return new_doc

    def _stroke_applied(self, stroke: Stroke | None) -> Document:
        """Pure: return the document with ``stroke`` applied to every selected
        element (no write). Mirrors the Rust ``stroke_applied``."""
        doc = self._model.document
        new_doc = doc
        for es in doc.selection:
            elem = new_doc.get_element_opt(es.path)
            if elem is None:
                continue
            new_elem = map_paintable(elem, lambda e: _with_stroke(e, stroke))
            if new_elem is not elem:
                new_doc = new_doc.replace_element(es.path, new_elem)
        return new_doc

    def set_selection_fill(self, fill: Fill | None) -> None:
        """Set the fill of all selected elements (undoable, self-bracketing)."""
        self._model.edit_document(self._fill_applied(fill))

    def map_selection_fill(self, fn) -> None:
        """Rewrite each selected element's fill through ``fn(Fill | None) -> Fill | None``
        (whole-element fill choice, clearing tspan overrides via ``with_fill``).
        Mirrors Rust ``Controller::map_selection_fill``."""
        doc = self._model.document
        new_doc = doc
        for es in doc.selection:
            elem = new_doc.get_element_opt(es.path)
            if elem is None:
                continue
            new_elem = map_paintable(
                elem, lambda e: _with_fill(e, fn(_element_fill(e))))
            if new_elem is not elem:
                new_doc = new_doc.replace_element(es.path, new_elem)
        self._model.edit_document(new_doc)

    def edit_selection_color(self, edit: str, fill_on_top: bool,
                             opacity: float | None = None) -> bool:
        """Apply a per-range colour or fill-opacity edit (``invert``,
        ``complement``, ``grayscale``, or ``fill_opacity``) to every selected
        paintable leaf (TSPAN.md, Row 623). For Text / TextPath on the fill
        side, acts on each range's own effective fill rather than clearing
        per-tspan overrides. No-op (no undo step) when nothing changes."""
        import math
        from geometry.element import RgbColor, map_element_fills

        def _u8(v: float) -> int:
            return max(0, min(255, int(math.floor(v * 255.0 + 0.5))))

        def _transform_color(color):
            r_f, g_f, b_f, a = color.to_rgba()
            r, g, b = _u8(r_f), _u8(g_f), _u8(b_f)
            if edit == "invert":
                nr, ng, nb = 255 - r, 255 - g, 255 - b
            elif edit == "complement":
                s = max(r, g, b) + min(r, g, b)
                nr, ng, nb = s - r, s - g, s - b
            elif edit == "grayscale":
                lum = max(0, min(255, int(math.floor(
                    0.299 * r + 0.587 * g + 0.114 * b + 0.5))))
                nr, ng, nb = lum, lum, lum
            else:
                return color
            if (nr, ng, nb) == (r, g, b):
                return color
            return RgbColor(nr / 255.0, ng / 255.0, nb / 255.0, a)

        if edit == "fill_opacity":
            if opacity is None or isinstance(opacity, bool):
                return False
            clamped = max(0.0, min(1.0, float(opacity)))
            def _edit_fill(f: Fill) -> Fill:
                return replace(f, opacity=clamped)
            def _edit_stroke(s: Stroke) -> Stroke:
                return replace(s, opacity=clamped)
        elif edit in ("invert", "complement", "grayscale"):
            def _edit_fill(f: Fill) -> Fill:
                nc = _transform_color(f.color)
                return f if nc == f.color else replace(f, color=nc)
            def _edit_stroke(s: Stroke) -> Stroke:
                nc = _transform_color(s.color)
                return s if nc == s.color else replace(s, color=nc)
        else:
            return False

        doc = self._model.document
        if not doc.selection:
            return False
        from geometry.element import map_element_strokes
        new_doc = doc
        for es in doc.selection:
            elem = doc.get_element_opt(es.path)  # as it was: a member named beside its group changes once
            if elem is None:
                continue
            if fill_on_top:
                new_elem = map_paintable(
                    elem, lambda e: map_element_fills(e, _edit_fill))
            else:
                new_elem = map_paintable(
                    elem, lambda e: map_element_strokes(e, _edit_stroke))
            if new_elem != elem:
                new_doc = new_doc.replace_element(es.path, new_elem)
        if new_doc == doc:
            return False
        self._model.edit_document(new_doc)
        return True

    def swap_selection_paint(self) -> bool:
        """Exchange the fill and the stroke of every selected paintable leaf,
        each its own two (``geometry.element.swap_paint``). No undo step when
        nothing changes. Mirrors the Rust ``Controller::swap_selection_paint``."""
        from geometry.element import swap_paint
        return self._map_selection_leaves(swap_paint)

    def swap_selection_arrowheads(self) -> bool:
        """Exchange the two arrowheads of every selected stroke, each its own
        two (``geometry.element.swap_arrowheads``). No undo step when nothing
        changes. Mirrors the Rust ``Controller::swap_selection_arrowheads``."""
        from geometry.element import swap_arrowheads
        return self._map_selection_leaves(swap_arrowheads)

    def _map_selection_leaves(self, fn) -> bool:
        """Pass every selected paintable leaf, as it was, through ``fn``."""
        doc = self._model.document
        new_doc = doc
        for es in doc.selection:
            elem = doc.get_element_opt(es.path)
            if elem is None:
                continue
            new_elem = map_paintable(elem, fn)
            if new_elem != elem:
                new_doc = new_doc.replace_element(es.path, new_elem)
        if new_doc is doc:
            return False
        self._model.edit_document(new_doc)
        return True

    def set_selection_fill_live(self, fill: Fill | None) -> None:
        """Live, NON-undoable fill set for per-tick color-slider drag
        (``set_active_color_live``). Undo is captured once on pointer-up by
        ``set_active_color``, so the drag must NOT push checkpoints. Mirrors the
        Rust ``set_selection_fill_live`` (OP_LOG.md §7/§8 live-drag)."""
        self._model.set_document_unbracketed(self._fill_applied(fill))

    def map_selection_stroke(self, fn, *, clear_none: bool = False) -> None:
        """Rewrite each selected element's stroke through ``fn(Stroke | None) -> Stroke | None``
        (TSPAN.md, Row 754). ``clear_none=True`` for choosing a stroke colour
        (returns explicit ``"none"`` tspans to inherit); ``clear_none=False``
        for single-property edits (preserves explicit ``"none"`` tspans)."""
        from geometry.element import map_element_strokes_opt
        doc = self._model.document
        new_doc = doc
        for es in doc.selection:
            elem = new_doc.get_element_opt(es.path)
            if elem is None:
                continue
            new_elem = map_paintable(
                elem, lambda e: map_element_strokes_opt(e, fn, clear_none=clear_none))
            if new_elem is not elem:
                new_doc = new_doc.replace_element(es.path, new_elem)
        self._model.edit_document(new_doc)

    def set_selection_stroke(self, stroke: Stroke | None) -> None:
        """Set the stroke of all selected elements (undoable, self-bracketing)."""
        self._model.edit_document(self._stroke_applied(stroke))

    def set_selection_stroke_live(self, stroke: Stroke | None) -> None:
        """Live, NON-undoable stroke set for per-tick color drag (see
        ``set_selection_fill_live``). Mirrors the Rust
        ``set_selection_stroke_live``."""
        self._model.set_document_unbracketed(self._stroke_applied(stroke))

    def set_selection_stroke_brush(self, slug: str | None) -> None:
        """Set stroke_brush on every selected element (paths only).
        Used by apply_brush_to_selection / remove_brush_from_selection."""
        doc = self._model.document
        new_doc = doc
        for es in doc.selection:
            elem = new_doc.get_element_opt(es.path)
            if elem is None:
                continue
            new_elem = map_paintable(elem, lambda e: _put_stroke_brush_on(e, slug))
            if new_elem is not elem:
                new_doc = new_doc.replace_element(es.path, new_elem)
        self._model.edit_document(new_doc)

    def set_selection_stroke_brush_overrides(self, overrides: str | None) -> None:
        """Set stroke_brush_overrides on every selected element (paths only)."""
        doc = self._model.document
        new_doc = doc
        for es in doc.selection:
            elem = new_doc.get_element_opt(es.path)
            if elem is None:
                continue
            new_elem = map_paintable(elem, lambda e: _with_stroke_brush_overrides(e, overrides))
            if new_elem is not elem:
                new_doc = new_doc.replace_element(es.path, new_elem)
        self._model.edit_document(new_doc)

    def set_selection_fill_gradient(self, gradient: Gradient | None) -> None:
        """Phase 5: set the fill_gradient of all selected elements.

        Pass None to clear (demote to solid; the underlying solid Fill
        is left untouched as the demote-target color).
        """
        doc = self._model.document
        new_doc = doc
        for es in doc.selection:
            elem = new_doc.get_element_opt(es.path)
            if elem is None:
                continue
            new_elem = map_paintable(elem, lambda e: _with_fill_gradient(e, gradient))
            if new_elem is not elem:
                new_doc = new_doc.replace_element(es.path, new_elem)
        self._model.edit_document(new_doc)

    def promote_selection_to_gradient(self, fill_on_top: bool) -> None:
        """Every selected paintable member whose active attribute (fill when
        ``fill_on_top``, else stroke) holds no gradient takes the seed of its
        own solid colour (``seed_gradient``); a member holding one keeps it.
        The solid fill/stroke is left alone: it is the demote target. Rust
        ``Controller::promote_selection_to_gradient``."""
        doc = self._model.document
        new_doc = doc
        for es in doc.selection:
            elem = new_doc.get_element_opt(es.path)
            if elem is None:
                continue
            new_elem = map_paintable(elem, lambda e: promote_leaf_to_gradient(e, fill_on_top))
            if new_elem != elem:
                new_doc = new_doc.replace_element(es.path, new_elem)
        if new_doc is not doc:
            self._model.edit_document(new_doc)

    def demote_selection_to_solid(self, fill_on_top: bool) -> None:
        """Every selected paintable member whose active attribute holds a
        gradient takes its first stop as the solid and loses the gradient
        (``demote_leaf_to_solid``); nothing to demote: the document is not
        edited. Rust ``Controller::demote_selection_to_solid``."""
        doc = self._model.document
        new_doc = doc
        for es in doc.selection:
            elem = new_doc.get_element_opt(es.path)
            if elem is None:
                continue
            new_elem = map_paintable(elem, lambda e: demote_leaf_to_solid(e, fill_on_top))
            if new_elem != elem:
                new_doc = new_doc.replace_element(es.path, new_elem)
        if new_doc is not doc:
            self._model.edit_document(new_doc)

    def set_selection_stroke_gradient(self, gradient: Gradient | None) -> None:
        """Phase 5: set the stroke_gradient of all selected elements."""
        doc = self._model.document
        new_doc = doc
        for es in doc.selection:
            elem = new_doc.get_element_opt(es.path)
            if elem is None:
                continue
            new_elem = map_paintable(elem, lambda e: _with_stroke_gradient(e, gradient))
            if new_elem is not elem:
                new_doc = new_doc.replace_element(es.path, new_elem)
        self._model.edit_document(new_doc)

    def set_selection_width_profile(
        self, points_for: Callable[[Element], tuple[StrokeWidthPoint, ...]],
    ) -> None:
        """Set each selected element's variable-width stroke profile, through
        containers, with the points computed per paintable leaf by
        ``points_for`` so each leaf's profile scales by its own stroke width."""
        doc = self._model.document
        if not doc.selection:
            return
        new_doc = doc
        for es in doc.selection:
            elem = new_doc.get_element_opt(es.path)
            if elem is None:
                continue
            new_elem = map_paintable(
                elem, lambda leaf: _with_width_points(leaf, points_for(leaf)))
            if new_elem is not elem:
                new_doc = new_doc.replace_element(es.path, new_elem)
        self._model.edit_document(new_doc)

    # ── Opacity mask lifecycle (OPACITY.md § States) ─────────────

    def make_mask_on_selection(self, clip: bool, invert: bool) -> None:
        """Create an opacity mask on every selected element that does
        not already have one. The subtree starts as an empty ``Group``;
        users populate it via the MASK_PREVIEW click (Phase 4). ``clip``
        and ``invert`` come from the document preferences
        ``new_masks_clipping`` / ``new_masks_inverted``.
        """
        doc = self._model.document
        if not doc.selection:
            return
        new_doc = doc
        for es in doc.selection:
            elem = new_doc.get_element_opt(es.path)
            if elem is None or elem.mask is not None:
                continue
            m = Mask(
                subtree=Group(),
                clip=clip,
                invert=invert,
                disabled=False,
                linked=True,
                unlink_transform=None,
            )
            new_doc = new_doc.replace_element(es.path, _with_mask(elem, m))
        self._model.edit_document(new_doc)

    def release_mask_on_selection(self) -> None:
        """Remove the opacity mask from every selected element."""
        doc = self._model.document
        if not doc.selection:
            return
        new_doc = doc
        for es in doc.selection:
            elem = new_doc.get_element_opt(es.path)
            if elem is None or elem.mask is None:
                continue
            new_doc = new_doc.replace_element(es.path, _with_mask(elem, None))
        self._model.edit_document(new_doc)

    def _update_mask_on_selection(self, transform) -> None:
        """Apply ``transform`` (Mask -> Mask) to every selected element's
        mask. Elements without a mask are skipped.
        """
        doc = self._model.document
        new_doc = doc
        for es in doc.selection:
            elem = new_doc.get_element_opt(es.path)
            if elem is None or elem.mask is None:
                continue
            new_doc = new_doc.replace_element(es.path, _with_mask(elem, transform(elem.mask)))
        self._model.edit_document(new_doc)

    def set_mask_clip_on_selection(self, clip: bool) -> None:
        """Set ``mask.clip`` on every selected element that has a mask."""
        self._update_mask_on_selection(lambda m: dataclasses.replace(m, clip=clip))

    def set_mask_invert_on_selection(self, invert: bool) -> None:
        """Set ``mask.invert`` on every selected element that has a mask."""
        self._update_mask_on_selection(lambda m: dataclasses.replace(m, invert=invert))

    def toggle_mask_disabled_on_selection(self) -> None:
        """Toggle ``mask.disabled`` on every selected mask, driven by
        the first selected element's current state.
        """
        fm = first_mask(self._model.document)
        if fm is None:
            return
        new_state = not fm.disabled
        self._update_mask_on_selection(
            lambda m: dataclasses.replace(m, disabled=new_state))

    def toggle_mask_linked_on_selection(self) -> None:
        """Toggle ``mask.linked`` on every selected mask. On unlink,
        captures each element's current transform into
        ``unlink_transform``. On relink, clears ``unlink_transform``.
        """
        fm = first_mask(self._model.document)
        if fm is None:
            return
        new_linked = not fm.linked
        doc = self._model.document
        new_doc = doc
        for es in doc.selection:
            elem = new_doc.get_element_opt(es.path)
            if elem is None or elem.mask is None:
                continue
            capture = None if new_linked else getattr(elem, 'transform', None)
            new_mask = dataclasses.replace(
                elem.mask, linked=new_linked, unlink_transform=capture)
            new_doc = new_doc.replace_element(es.path, _with_mask(elem, new_mask))
        self._model.edit_document(new_doc)

    def release_transform(self) -> None:
        """Release Transform: every selected TransformedElem (including any
        inside a selected Group or Layer) is replaced in place by its
        ``released()`` child in one undoable edit. Mirrors Rust
        ``Controller::release_transform``.
        """
        doc = self._model.document
        paths: list[ElementPath] = []

        def _wrappers(elem: Element, path: ElementPath) -> None:
            if isinstance(elem, TransformedElem):
                paths.append(path)
            elif isinstance(elem, Group):  # Layer is a Group subclass
                for i, child in enumerate(elem.children):
                    _wrappers(child, path + (i,))

        for es in doc.selection:
            elem = doc.get_element_opt(es.path)
            if elem is not None:
                _wrappers(elem, es.path)
        if not paths:
            return
        unique_paths = sorted(set(paths), reverse=True)
        from document.op_apply import PathRemap
        from geometry.element import BlendMode
        from geometry.transformed import keeps_its_operation

        def _wearing_wraps_in_group(worn: TransformedElem, child_blend: BlendMode) -> bool:
            blends = child_blend != BlendMode.NORMAL
            return worn.mask is not None or (
                blends and (worn.opacity < 1.0 or worn.blend_mode != BlendMode.NORMAL)
            )

        def _collect_release_steps(elem: Element, path: ElementPath, baking: bool, out: list[PathRemap]) -> BlendMode:
            if isinstance(elem, TransformedElem):
                if baking:
                    if elem.scale_strokes:
                        child_mode = _collect_release_steps(elem.child, path + (0,), True, out)
                        if _wearing_wraps_in_group(elem, child_mode):
                            return elem.blend_mode
                        out.append(PathRemap.unpack_group(path, 1))
                        return child_mode if child_mode != BlendMode.NORMAL else elem.blend_mode
                    return elem.blend_mode
                if not elem.scale_strokes and keeps_its_operation(elem.child):
                    return elem.blend_mode
                if elem.scale_strokes:
                    child_mode = elem.child.blend_mode
                else:
                    child_mode = _collect_release_steps(elem.child, path + (0,), True, out)
                if _wearing_wraps_in_group(elem, child_mode):
                    return elem.blend_mode
                out.append(PathRemap.unpack_group(path, 1))
                return child_mode if child_mode != BlendMode.NORMAL else elem.blend_mode
            if baking:
                if isinstance(elem, Group):
                    for i in range(len(elem.children) - 1, -1, -1):
                        _collect_release_steps(elem.children[i], path + (i,), True, out)
                    return elem.blend_mode
                if keeps_its_operation(elem):
                    # map_element_geometry wraps Reference/Recorded/Generated in a new TransformedElem.
                    out.append(PathRemap.unpack_group(path, 1).inverse())
                    return BlendMode.NORMAL
                # CompoundShape operands are not path-addressable.
            return elem.blend_mode

        steps: list[PathRemap] = []
        new_doc = doc
        for path in unique_paths:
            elem = new_doc.get_element_opt(path)
            if isinstance(elem, TransformedElem):
                _collect_release_steps(elem, path, False, steps)
                new_doc = new_doc.replace_element(path, elem.released())
        if steps:
            self._model.edit_document_with_remap(new_doc, PathRemap.sequence(steps))
        else:
            self._model.edit_document(new_doc)


# -- Fill/Stroke summary types --

@dataclass(frozen=True)
class FillSummaryNoSelection:
    """No elements are selected."""
    pass


@dataclass(frozen=True)
class FillSummaryUniform:
    """All selected elements have the same fill."""
    fill: Fill | None


@dataclass(frozen=True)
class FillSummaryMixed:
    """Selected elements have different fills."""
    pass


FillSummary = FillSummaryNoSelection | FillSummaryUniform | FillSummaryMixed


@dataclass(frozen=True)
class StrokeSummaryNoSelection:
    """No elements are selected."""
    pass


@dataclass(frozen=True)
class StrokeSummaryUniform:
    """All selected elements have the same stroke."""
    stroke: Stroke | None


@dataclass(frozen=True)
class StrokeSummaryMixed:
    """Selected elements have different strokes."""
    pass


StrokeSummary = StrokeSummaryNoSelection | StrokeSummaryUniform | StrokeSummaryMixed


def selection_fill_summary(doc: Document) -> FillSummary:
    """Compute the fill summary for the current selection."""
    if not doc.selection:
        return FillSummaryNoSelection()
    from geometry.element import Text, TextPath, TransformedElem
    # A selected CONTAINER summarises the paint of its members, at any depth
    # (the read twin of map_paintable), as in the ports: reading the Group's
    # own paint reported "none" for a group whose members all carry one.
    # For Text / TextPath (TSPAN.md, Row 623), inspect every non-empty tspan's
    # effective fill so a text whose words carry differing fills reports Mixed.
    def _leaf_fills(elem):
        if isinstance(elem, TransformedElem):
            out = []
            for inner in paintable_leaves(elem.child):
                out.extend(_leaf_fills(inner))
            return out
        if isinstance(elem, (Text, TextPath)):
            non_empty = [t for t in elem.tspans if t.content]
            return ([t.effective_fill(elem.fill) for t in non_empty]
                    if non_empty else [elem.fill])
        return [_element_fill(elem)]

    first = None
    first_set = False
    for es in doc.selection:
        elem = doc.get_element_opt(es.path)
        if elem is None:
            continue
        for leaf in paintable_leaves(elem):
            for fill in _leaf_fills(leaf):
                if not first_set:
                    first = fill
                    first_set = True
                elif first != fill:
                    return FillSummaryMixed()
    return FillSummaryUniform(fill=first)


def _selection_effective_strokes(doc: Document) -> tuple[list[Stroke | None], bool]:
    """Return ``(strokes, has_text)`` over every selected paintable leaf.

    For Text and TextPath (TSPAN.md, Row 754), inspects every non-empty tspan's
    effective stroke (or the element's own stroke when empty).
    """
    out: list[Stroke | None] = []
    has_text = False
    for es in doc.selection:
        elem = doc.get_element_opt(es.path)
        if elem is None:
            continue
        for leaf in _painted_leaves(elem):
            strokes, is_text = _leaf_strokes(leaf)
            out += strokes
            has_text = has_text or is_text
    return out, has_text


def _painted_leaves(elem):
    """The paintable leaves of ``elem``, those of a transformed element too."""
    from geometry.element import TransformedElem
    for leaf in paintable_leaves(elem):
        if isinstance(leaf, TransformedElem):
            yield from _painted_leaves(leaf.child)
        else:
            yield leaf


def _leaf_strokes(leaf) -> tuple[list[Stroke | None], bool]:
    """The strokes one leaf is painted with, and whether it is a text: a text
    has one for every range that is not empty."""
    from geometry.element import Text, TextPath
    if not isinstance(leaf, (Text, TextPath)):
        return [_element_stroke(leaf)], False
    ranges = [t for t in leaf.tspans if t.content]
    return [t.effective_stroke(leaf.stroke) for t in ranges] or [leaf.stroke], True


def selection_panel_strokes(doc: Document) -> tuple[list[Stroke | None], bool]:
    """The strokes the Stroke panel shows, and whether they differ (STROKE.md,
    "The display side has its own rule"): those of every selected element, a
    group's members and a text's ranges each for itself."""
    strokes, _ = _selection_effective_strokes(doc)
    return strokes, any(s != strokes[0] for s in strokes)


def selection_stroke_summary(doc: Document) -> StrokeSummary:
    """Compute the stroke summary for the current selection."""
    if not doc.selection:
        return StrokeSummaryNoSelection()
    # A selected CONTAINER summarises the paint of its members, at any depth
    # (the read twin of map_paintable), as in the ports: reading the Group's
    # own paint reported "none" for a group whose members all carry one.
    # For Text / TextPath (TSPAN.md, Row 754), inspect every non-empty tspan's
    # effective stroke so a text whose words carry differing strokes reports Mixed.
    strokes, _ = _selection_effective_strokes(doc)
    first = None
    first_set = False
    for stroke in strokes:
        if not first_set:
            first = stroke
            first_set = True
        elif first != stroke:
            return StrokeSummaryMixed()
    return StrokeSummaryUniform(stroke=first)


@dataclass(frozen=True)
class StrokePanelSummary:
    """The Stroke panel's summary of the selected strokes, property by property
    (TSPAN.md, Row 754). Each field holds the value they all share, or ``None``
    when two differ (or when one is no stroke)."""
    has_any_stroke: bool = False
    width: float | None = None
    linecap: object | None = None
    linejoin: object | None = None
    miter_limit: float | None = None
    align: object | None = None
    dashed: bool | None = None
    dash_pattern: tuple[float, ...] | None = None
    #: The six lengths one by one, where the patterns differ too.
    dash_lengths: tuple[float | None, ...] = (None,) * 6
    dash_align_anchors: bool | None = None
    start_arrow: object | None = None
    end_arrow: object | None = None
    start_arrow_scale: float | None = None
    end_arrow_scale: float | None = None
    arrow_align: object | None = None


def _dash_length(s: Stroke, i: int) -> float | None:
    """Length ``i`` of the pattern; an odd one goes round twice, as painted."""
    n = len(s.dash_pattern)
    return s.dash_pattern[i % n] if i < n or (n % 2 and i < 2 * n) else None


def selection_stroke_panel_summary(doc: Document) -> StrokePanelSummary:
    """What the strokes that the panel shows share
    (:func:`selection_panel_strokes`), one property at a time."""
    if not doc.selection:
        return StrokePanelSummary()
    strokes, _ = selection_panel_strokes(doc)
    if not strokes:
        return StrokePanelSummary()
    has_any = any(s is not None for s in strokes)
    if not has_any or any(s is None for s in strokes):
        return StrokePanelSummary(has_any_stroke=has_any)

    def _common(getter):
        vals = [getter(s) for s in strokes]
        first = vals[0]
        return first if all(v == first for v in vals[1:]) else None

    return StrokePanelSummary(
        has_any_stroke=True,
        width=_common(lambda s: s.width),
        linecap=_common(lambda s: s.linecap),
        linejoin=_common(lambda s: s.linejoin),
        miter_limit=_common(lambda s: s.miter_limit),
        align=_common(lambda s: s.align),
        dashed=_common(lambda s: bool(s.dash_pattern)),
        dash_pattern=_common(lambda s: tuple(s.dash_pattern)),
        dash_lengths=tuple(_common(lambda s, i=i: _dash_length(s, i)) for i in range(6)),
        dash_align_anchors=_common(lambda s: s.dash_align_anchors),
        start_arrow=_common(lambda s: s.start_arrow),
        end_arrow=_common(lambda s: s.end_arrow),
        start_arrow_scale=_common(lambda s: s.start_arrow_scale),
        end_arrow_scale=_common(lambda s: s.end_arrow_scale),
        arrow_align=_common(lambda s: s.arrow_align),
    )
