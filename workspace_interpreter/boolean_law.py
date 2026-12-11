"""The destructive Boolean apply law — the reference interpreter's executable meaning.

Mirrors Rust's ``jas_dioxus/src/interpreter/boolean_host.rs`` (the
``Destructive`` arm) and ``Controller::apply_destructive_boolean`` /
``apply_destructive_boolean_minting`` in
``jas_dioxus/src/document/controller.rs``.

The nine destructive Boolean operations (``boolean_union``,
``boolean_subtract_front``, ``boolean_intersection``, ``boolean_exclude``,
``boolean_divide``, ``boolean_trim``, ``boolean_merge``, ``boolean_crop``,
``boolean_subtract_back``) read the five ``boolean_*`` state options from the
store, run the polygon algorithm from the live ``jas/algorithms/boolean.py``
and ``jas/geometry/live.py``, preserve or mint element identity and common
properties per EDIT_SEMANTICS_FREEZE §3.6, and — when
``boolean_apply_simplify_after_op`` is true — run
``Controller.simplify_selection`` on the resulting selection.
"""

from __future__ import annotations

import dataclasses
import math
from dataclasses import dataclass
from typing import Any, Callable

#: Default geometric tolerance in points (0.01 mm), matching
#: ``workspace/state.yaml`` (``boolean_precision``) and Rust's
#: ``BooleanOptions::default()``.
DEFAULT_PRECISION: float = 0.0283

#: Default Schneider curve-fit tolerance in points, matching
#: ``workspace/state.yaml`` (``boolean_simplify_precision``) and Rust's
#: ``BooleanOptions::default()``.
DEFAULT_SIMPLIFY_PRECISION: float = 0.5

#: The nine destructive Boolean effect keys, mirroring Rust's
#: ``boolean_host::DESTRUCTIVE``.
DESTRUCTIVE_BOOLEAN_OPS: tuple[str, ...] = (
    "boolean_union",
    "boolean_subtract_front",
    "boolean_intersection",
    "boolean_exclude",
    "boolean_divide",
    "boolean_trim",
    "boolean_merge",
    "boolean_crop",
    "boolean_subtract_back",
)

_DESTRUCTIVE_OP_MAP: dict[str, str] = {
    key: key.removeprefix("boolean_") for key in DESTRUCTIVE_BOOLEAN_OPS
}


def destructive_op_name(key: str) -> str | None:
    """Return the bare op name (e.g. ``"union"``) when ``key`` is one of the
    nine destructive Boolean effect keys, else ``None``.
    Mirrors Rust's ``BooleanKey::from_key`` ``Destructive`` arm."""
    return _DESTRUCTIVE_OP_MAP.get(key)


@dataclass(frozen=True)
class BooleanOptions:
    """Document-scoped Boolean operation options.

    Mirrors Rust's ``document::controller::BooleanOptions`` and
    ``boolean_host::options_from_store``.
    """

    precision: float = DEFAULT_PRECISION
    remove_redundant_points: bool = False
    divide_remove_unpainted: bool = False
    apply_simplify_after_op: bool = False
    simplify_precision: float = DEFAULT_SIMPLIFY_PRECISION

    @classmethod
    def from_store(cls, store) -> "BooleanOptions":
        """Read the five ``boolean_*`` state keys from ``store``, falling back
        to each field's default when absent or mistyped.
        Mirrors Rust's ``boolean_host::options_from_store``."""
        d = cls()

        def _num(key: str, default: float) -> float:
            v = store.get(key)
            if isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v):
                return float(v)
            return default

        def _flag(key: str, default: bool) -> bool:
            v = store.get(key)
            if isinstance(v, bool):
                return v
            return default

        return cls(
            precision=_num("boolean_precision", d.precision),
            remove_redundant_points=_flag(
                "boolean_remove_redundant_points", d.remove_redundant_points
            ),
            divide_remove_unpainted=_flag(
                "boolean_divide_remove_unpainted", d.divide_remove_unpainted
            ),
            apply_simplify_after_op=_flag(
                "boolean_apply_simplify_after_op", d.apply_simplify_after_op
            ),
            simplify_precision=_num(
                "boolean_simplify_precision", d.simplify_precision
            ),
        )


def collapse_collinear_points(
    ring: list[tuple[float, float]], tol: float
) -> list[tuple[float, float]]:
    """Single-pass removal of ring points whose perpendicular distance to the
    line through their two neighbors is strictly less than ``tol``. Returns
    the original ring when collapse would leave fewer than 3 points.

    Mirrors Rust's ``collapse_collinear_points`` in
    ``jas_dioxus/src/document/controller.rs``.
    """
    n = len(ring)
    if n < 3:
        return ring
    keep = [True] * n
    for i in range(n):
        prev = ring[(i + n - 1) % n]
        cur = ring[i]
        nxt = ring[(i + 1) % n]
        dx = nxt[0] - prev[0]
        dy = nxt[1] - prev[1]
        seg_len = math.sqrt(dx * dx + dy * dy)
        if seg_len == 0.0:
            keep[i] = False
            continue
        num = abs(
            (nxt[0] - prev[0]) * (prev[1] - cur[1])
            - (prev[0] - cur[0]) * (nxt[1] - prev[1])
        )
        if num / seg_len < tol:
            keep[i] = False
    collapsed = [p for p, k in zip(ring, keep) if k]
    return ring if len(collapsed) < 3 else collapsed


@dataclass
class _CommonProps:
    """Element common properties carried across boolean preservation rules."""

    opacity: float
    transform: Any
    locked: bool
    visibility: Any
    blend_mode: Any
    mask: Any
    name: str | None
    id: str | None
    tool_origin: str | None


@dataclass(frozen=True)
class _StrokeProfile:
    """Path-only stroke profile fields that cannot be demoted to a Polygon."""

    width_points: tuple
    stroke_brush: str | None
    stroke_brush_overrides: str | None


def _fills_merge_equal(a, b) -> bool:
    """MERGE predicate: both fills present with exactly equal solid color.
    Mirrors Rust's ``fills_merge_equal``."""
    if a is None or b is None:
        return False
    return a.color == b.color


def _first_paintable(elem):
    """First paintable leaf inside ``elem``, depth-first, or ``None`` for an
    empty container. Mirrors Rust's ``first_paintable``."""
    from geometry.element import Group, Layer

    if isinstance(elem, (Group, Layer)):
        for c in elem.children:
            found = _first_paintable(c)
            if found is not None:
                return found
        return None
    return elem


def _operand_leaves(elem) -> list:
    """Every element an operand speaks for: itself for a leaf, its paintable
    leaves for a container. Mirrors Rust's ``operand_leaves``."""
    from geometry.element import Group, Layer, paintable_leaves

    if not isinstance(elem, (Group, Layer)):
        return [elem]
    return paintable_leaves(elem)


def _resolved_fill(elem):
    leaf = _first_paintable(elem)
    return getattr(leaf, "fill", None) if leaf is not None else None


def _resolved_stroke(elem):
    leaf = _first_paintable(elem)
    return getattr(leaf, "stroke", None) if leaf is not None else None


def _resolved_stroke_profile(elem) -> _StrokeProfile | None:
    """Path stroke-profile fields resolved through a container, or ``None``
    when absent. Mirrors Rust's ``resolved_stroke_profile``."""
    from geometry.element import Path

    leaf = _first_paintable(elem)
    if not isinstance(leaf, Path):
        return None
    if (
        not leaf.width_points
        and leaf.stroke_brush is None
        and leaf.stroke_brush_overrides is None
    ):
        return None
    return _StrokeProfile(
        width_points=leaf.width_points,
        stroke_brush=leaf.stroke_brush,
        stroke_brush_overrides=leaf.stroke_brush_overrides,
    )


def _resolved_opacity(elem) -> float:
    """Composed opacity down the container chain to the first paintable leaf.
    Mirrors Rust's ``resolved_opacity``."""
    from geometry.element import Group, Layer

    own = getattr(elem, "opacity", 1.0)
    if not isinstance(elem, (Group, Layer)):
        return own
    for c in elem.children:
        if _first_paintable(c) is not None:
            return own * _resolved_opacity(c)
    return own


def _common_of(elem) -> _CommonProps:
    from geometry.element import BlendMode, Visibility

    return _CommonProps(
        opacity=getattr(elem, "opacity", 1.0),
        transform=getattr(elem, "transform", None),
        locked=getattr(elem, "locked", False),
        visibility=getattr(elem, "visibility", Visibility.PREVIEW),
        blend_mode=getattr(elem, "blend_mode", BlendMode.NORMAL),
        mask=getattr(elem, "mask", None),
        name=getattr(elem, "name", None),
        id=getattr(elem, "id", None),
        tool_origin=getattr(elem, "tool_origin", None),
    )


def _unanimous(sources: list, getter: Callable[[Any], Any]) -> tuple[bool, Any]:
    if not sources:
        return (False, None)
    first = getter(sources[0])
    if all(getter(e) == first for e in sources[1:]):
        return (True, first)
    return (False, None)


def _merged_common(sources: list, front) -> _CommonProps:
    """Common properties of an N -> 1 merge product, minus its id.
    Mirrors Rust's ``merged_common`` (EDIT_SEMANTICS_FREEZE §3.3)."""
    from geometry.element import BlendMode, Visibility

    common = _CommonProps(
        opacity=_resolved_opacity(front),
        transform=None,
        locked=False,
        visibility=Visibility.PREVIEW,
        blend_mode=getattr(front, "blend_mode", BlendMode.NORMAL),
        mask=None,
        name=None,
        id=None,
        tool_origin=None,
    )
    ok, v = _unanimous(sources, lambda e: getattr(e, "transform", None))
    if ok:
        common.transform = v
    ok, v = _unanimous(sources, lambda e: getattr(e, "locked", False))
    if ok:
        common.locked = v
    ok, v = _unanimous(sources, lambda e: getattr(e, "visibility", Visibility.PREVIEW))
    if ok:
        common.visibility = v
    ok, v = _unanimous(sources, lambda e: getattr(e, "mask", None))
    if ok:
        common.mask = v
    ok, v = _unanimous(sources, lambda e: getattr(e, "tool_origin", None))
    if ok:
        common.tool_origin = v
    named = [e for e in sources if getattr(e, "name", None) is not None]
    ok, v = _unanimous(named, lambda e: getattr(e, "name", None))
    if ok:
        common.name = v
    return common


def _source_common(elem) -> _CommonProps:
    """Common properties inherited from a source operand that may be a
    container. Mirrors Rust's ``source_common``."""
    from geometry.element import BlendMode, Group, Layer

    if not isinstance(elem, (Group, Layer)):
        return _common_of(elem)
    leaves = _operand_leaves(elem)
    if len(leaves) == 0:
        common = _common_of(elem)
    elif len(leaves) == 1:
        common = _common_of(leaves[0])
    else:
        common = _merged_common(leaves, leaves[0])
    common.opacity = _resolved_opacity(elem)
    common.blend_mode = getattr(elem, "blend_mode", BlendMode.NORMAL)
    return common


def _mint_one_unique_id(
    existing_ids: set[str], mint: Callable[[], str]
) -> str | None:
    """Mint one unique id not in ``existing_ids``, retrying up to 100 times
    and recording it in ``existing_ids``. Mirrors Rust's
    ``mint_unique_ids(1, &mut existing_ids, mint)``."""
    for _ in range(100):
        candidate = mint()
        if candidate not in existing_ids:
            existing_ids.add(candidate)
            return candidate
    return None


def _first_repeated_vertex(
    ring: list[tuple[float, float]]
) -> tuple[int, int] | None:
    """First repeated vertex ``(i, j)`` with ``i < j`` and ``ring[i] == ring[j]``,
    scanning ``j`` ascending then ``i`` ascending (so ``-0.0 == 0.0`` and
    ``NaN != NaN``). Mirrors Rust's ``first_repeated_vertex`` in
    ``jas_dioxus/src/algorithms/boolean.rs``."""
    seen: dict[tuple[float, float], int] = {}
    for j, (x, y) in enumerate(ring):
        if math.isnan(x) or math.isnan(y):
            continue
        key = (x + 0.0, y + 0.0)
        i = seen.get(key)
        if i is not None:
            return (i, j)
        seen[key] = j
    return None


def _split_pinched_ring(
    ring: list[tuple[float, float]], out: list[list[tuple[float, float]]]
) -> None:
    if len(ring) < 3:
        return
    repeat = _first_repeated_vertex(ring)
    if repeat is None:
        out.append(ring)
        return
    i, j = repeat
    lobe = ring[i:j]
    rest = ring[:i] + ring[j:]
    _split_pinched_ring(lobe, out)
    _split_pinched_ring(rest, out)


def _split_pinched_rings(
    rings: list[list[tuple[float, float]]]
) -> list[list[tuple[float, float]]]:
    """Cut every ring that revisits a vertex into separate simple rings,
    lobe before remainder. Mirrors Rust's ``split_pinched_rings`` in
    ``jas_dioxus/src/algorithms/boolean.rs`` (which ``jas/algorithms/boolean.py``
    does not yet run at the end of ``_connect_edges``)."""
    out: list[list[tuple[float, float]]] = []
    for ring in rings:
        _split_pinched_ring(ring, out)
    return out


def _bool_union(a, b):
    from algorithms.boolean import boolean_union

    return _split_pinched_rings(boolean_union(a, b))


def _bool_intersect(a, b):
    from algorithms.boolean import boolean_intersect

    return _split_pinched_rings(boolean_intersect(a, b))


def _bool_subtract(a, b):
    from algorithms.boolean import boolean_subtract

    return _split_pinched_rings(boolean_subtract(a, b))


def _bool_exclude(a, b):
    from algorithms.boolean import boolean_exclude

    return _split_pinched_rings(boolean_exclude(a, b))


def _element_to_polygon_set(elem, precision: float):
    """Flatten ``elem`` to a PolygonSet, folding ``boolean_union`` across
    Group/Layer children to match Rust's ``union_of_members`` in
    ``jas_dioxus/src/geometry/live.rs``."""
    from geometry.element import Group, Layer
    from geometry.live import element_to_polygon_set

    if isinstance(elem, (Group, Layer)):
        if not elem.children:
            return []
        acc = _element_to_polygon_set(elem.children[0], precision)
        for child in elem.children[1:]:
            acc = _bool_union(acc, _element_to_polygon_set(child, precision))
        return acc
    return element_to_polygon_set(elem, precision)


def apply_destructive_boolean(
    model,
    op_name: str,
    options: BooleanOptions | None = None,
    mint: Callable[[], str] | None = None,
) -> None:
    """Apply one of the nine destructive Boolean operations to ``model``'s
    current selection.

    Mirrors Rust's ``Controller::apply_destructive_boolean`` /
    ``apply_destructive_boolean_minting`` in
    ``jas_dioxus/src/document/controller.rs``.
    Never opens or closes a transaction (``model.edit_document`` self-brackets
    only when no transaction is open, and joins an open one).
    """
    from document.artboard import generate_element_id
    from document.controller import element_ids
    from document.document import ElementSelection, Selection
    from geometry.element import (
        ClosePath,
        FillRule,
        LineTo,
        MoveTo,
        Path,
        Polygon,
    )

    if options is None:
        options = BooleanOptions()
    id_mint = mint if mint is not None else generate_element_id

    doc = model.document
    if not doc.selection:
        return
    paths = sorted(tuple(es.path) for es in doc.selection)
    if len(paths) < 2 or not paths[0]:
        return
    # Siblings only.
    parent = paths[0][:-1]
    if not all(len(p) == len(paths[0]) and p[:-1] == parent for p in paths):
        return

    elements = []
    for p in paths:
        elem = doc.get_element_opt(p)
        if elem is None:
            return
        elements.append(elem)

    # List of (PolygonSet, fill, stroke, _CommonProps, _StrokeProfile | None).
    outputs: list[tuple[list, Any, Any, _CommonProps, _StrokeProfile | None]] = []
    precision = options.precision

    if op_name in ("union", "intersection", "exclude"):
        operand_sets = [_element_to_polygon_set(e, precision) for e in elements]
        fold_fn = {
            "union": _bool_union,
            "intersection": _bool_intersect,
            "exclude": _bool_exclude,
        }[op_name]
        result = operand_sets[0]
        for b in operand_sets[1:]:
            result = fold_fn(result, b)
        front = elements[-1]
        sources = [leaf for e in elements for leaf in _operand_leaves(e)]
        common = _merged_common(sources, front)
        if any(getattr(e, "id", None) is not None for e in (*elements, *sources)):
            existing_ids = element_ids(doc)
            minted = _mint_one_unique_id(existing_ids, id_mint)
            if minted is None:
                return
            common.id = minted
        outputs.append((
            result,
            _resolved_fill(front),
            _resolved_stroke(front),
            common,
            None,
        ))
    elif op_name in ("subtract_front", "crop"):
        cutter = _element_to_polygon_set(elements[-1], precision)
        for survivor in elements[:-1]:
            survivor_set = _element_to_polygon_set(survivor, precision)
            if op_name == "crop":
                result = _bool_intersect(survivor_set, cutter)
            else:
                result = _bool_subtract(survivor_set, cutter)
            outputs.append((
                result,
                _resolved_fill(survivor),
                _resolved_stroke(survivor),
                _source_common(survivor),
                _resolved_stroke_profile(survivor),
            ))
    elif op_name == "subtract_back":
        cutter = _element_to_polygon_set(elements[0], precision)
        for survivor in elements[1:]:
            survivor_set = _element_to_polygon_set(survivor, precision)
            result = _bool_subtract(survivor_set, cutter)
            outputs.append((
                result,
                _resolved_fill(survivor),
                _resolved_stroke(survivor),
                _source_common(survivor),
                _resolved_stroke_profile(survivor),
            ))
    elif op_name == "divide":
        accumulator: list[tuple[list, int]] = []
        for i, op_elem in enumerate(elements):
            op_set = _element_to_polygon_set(op_elem, precision)
            new_acc: list[tuple[list, int]] = []
            remaining = list(op_set)
            for existing_region, existing_idx in accumulator:
                overlap = _bool_intersect(existing_region, op_set)
                if overlap:
                    new_acc.append((overlap, i))
                non_overlap = _bool_subtract(existing_region, op_set)
                if non_overlap:
                    new_acc.append((non_overlap, existing_idx))
                remaining = _bool_subtract(remaining, existing_region)
            if remaining:
                new_acc.append((remaining, i))
            accumulator = new_acc

        region_counts = [0] * len(elements)
        for _, idx in accumulator:
            region_counts[idx] += 1

        existing_ids = element_ids(doc)
        for region, paint_idx in accumulator:
            src = elements[paint_idx]
            common = _source_common(src)
            if region_counts[paint_idx] > 1:
                minted = _mint_one_unique_id(existing_ids, id_mint)
                if minted is None:
                    return
                common.id = minted
            outputs.append((
                region,
                _resolved_fill(src),
                _resolved_stroke(src),
                common,
                None,
            ))
    elif op_name in ("trim", "merge"):
        operand_sets = [_element_to_polygon_set(e, precision) for e in elements]
        trimmed: list[tuple[list, Any, Any, int]] = []
        for i in range(len(elements)):
            region = list(operand_sets[i])
            for later in operand_sets[i + 1:]:
                region = _bool_subtract(region, later)
            if region:
                trimmed.append((
                    region,
                    _resolved_fill(elements[i]),
                    _resolved_stroke(elements[i]),
                    i,
                ))
        if op_name == "trim":
            for region, fill, stroke, i in trimmed:
                outputs.append((
                    region,
                    fill,
                    stroke,
                    _source_common(elements[i]),
                    _resolved_stroke_profile(elements[i]),
                ))
        else:
            consumed = [False] * len(trimmed)
            existing_ids = element_ids(doc)
            for i in range(len(trimmed)):
                if consumed[i]:
                    continue
                consumed[i] = True
                region_i, fill_i, stroke_i, src_i = trimmed[i]
                merged = list(region_i)
                stroke_winner = stroke_i
                group: list[int] = [src_i]
                if fill_i is not None:
                    for j in range(i + 1, len(trimmed)):
                        if consumed[j]:
                            continue
                        if _fills_merge_equal(fill_i, trimmed[j][1]):
                            merged = _bool_union(merged, trimmed[j][0])
                            stroke_winner = trimmed[j][2]
                            group.append(trimmed[j][3])
                            consumed[j] = True
                front = elements[group[-1]]
                if len(group) == 1:
                    common = _source_common(front)
                else:
                    sources = [
                        leaf for k in group for leaf in _operand_leaves(elements[k])
                    ]
                    common = _merged_common(sources, front)
                    if any(
                        getattr(e, "id", None) is not None
                        for e in (*(elements[k] for k in group), *sources)
                    ):
                        minted = _mint_one_unique_id(existing_ids, id_mint)
                        if minted is None:
                            return
                        common.id = minted
                outputs.append((merged, fill_i, stroke_winner, common, None))
    else:
        return

    # Flatten (PolygonSet, paint, common, profile) outputs into Polygon/Path.
    new_elements = []
    for ps, fill, stroke, common, profile in outputs:
        if (
            op_name == "divide"
            and options.divide_remove_unpainted
            and fill is None
            and stroke is None
        ):
            continue
        kept = []
        for ring in ps:
            r = (
                collapse_collinear_points(ring, options.precision)
                if options.remove_redundant_points
                else ring
            )
            if len(r) >= 3:
                kept.append(r)

        if not kept:
            continue
        if len(kept) == 1 and profile is None:
            new_elements.append(
                Polygon(
                    points=tuple(kept[0]),
                    fill=fill,
                    stroke=stroke,
                    opacity=common.opacity,
                    transform=common.transform,
                    locked=common.locked,
                    visibility=common.visibility,
                    blend_mode=common.blend_mode,
                    mask=common.mask,
                    fill_gradient=None,
                    stroke_gradient=None,
                    name=common.name,
                    id=common.id,
                )
            )
        else:
            d = []
            for ring in kept:
                d.append(MoveTo(x=ring[0][0], y=ring[0][1]))
                for x, y in ring[1:]:
                    d.append(LineTo(x=x, y=y))
                d.append(ClosePath())
            new_elements.append(
                Path(
                    d=tuple(d),
                    fill=fill,
                    stroke=stroke,
                    width_points=profile.width_points if profile is not None else (),
                    opacity=common.opacity,
                    transform=common.transform,
                    locked=common.locked,
                    visibility=common.visibility,
                    blend_mode=common.blend_mode,
                    mask=common.mask,
                    fill_gradient=None,
                    stroke_gradient=None,
                    name=common.name,
                    stroke_brush=profile.stroke_brush if profile is not None else None,
                    stroke_brush_overrides=(
                        profile.stroke_brush_overrides if profile is not None else None
                    ),
                    tool_origin=common.tool_origin,
                    id=common.id,
                    fill_rule=FillRule.EVENODD,
                )
            )

    # Remove all original operands in reverse path order.
    new_doc = doc
    for p in reversed(paths):
        new_doc = new_doc.delete_element(p)

    # Insert new elements starting at paths[0]'s child_idx.
    insert_base = paths[0]
    if len(insert_base) >= 2:
        layer_idx = insert_base[0]
        child_idx = insert_base[1]
        layer = new_doc.layers[layer_idx]
        children = list(layer.children)
        for i, elem in enumerate(new_elements):
            insert_idx = child_idx + i
            if insert_idx <= len(children):
                children.insert(insert_idx, elem)
            else:
                children.append(elem)
        new_layer = dataclasses.replace(layer, children=tuple(children))
        new_layers = (
            new_doc.layers[:layer_idx]
            + (new_layer,)
            + new_doc.layers[layer_idx + 1:]
        )
        new_doc = dataclasses.replace(new_doc, layers=new_layers)

    # Select the new elements.
    new_selection: list[ElementSelection] = []
    if len(insert_base) >= 2:
        layer_idx = insert_base[0]
        base_child_idx = insert_base[1]
        for i in range(len(new_elements)):
            path = (layer_idx, base_child_idx + i)
            if new_doc.get_element_opt(path) is not None:
                new_selection.append(ElementSelection.all(path))
    new_doc = dataclasses.replace(new_doc, selection=Selection.of(new_selection))
    model.edit_document(new_doc)


def run_destructive_boolean(
    model,
    key: str,
    options: BooleanOptions | None = None,
    mint: Callable[[], str] | None = None,
) -> bool:
    """Run one of the nine destructive Boolean effect keys on ``model`` and,
    when ``options.apply_simplify_after_op`` is true, follow with
    ``Controller.simplify_selection``.

    Mirrors Rust's ``boolean_host::run`` ``Destructive`` arm. Returns
    ``False`` for any key this module does not host.
    """
    op_name = destructive_op_name(key)
    if op_name is None:
        return False
    opts = options if options is not None else BooleanOptions()
    apply_destructive_boolean(model, op_name, opts, mint=mint)
    if opts.apply_simplify_after_op:
        from document.controller import Controller

        Controller(model).simplify_selection(opts.simplify_precision)
    return True


def run_destructive_boolean_on_store(store, key: str) -> bool:
    """Effect-runner entry point: run ``key`` against ``store``'s held Model
    with ``BooleanOptions.from_store(store)`` and re-render ``store._document``
    when the document changed."""
    op_name = destructive_op_name(key)
    if op_name is None:
        return False
    if store._document is None:
        return True
    options = BooleanOptions.from_store(store)
    model = store._held_model()
    before = model.document
    run_destructive_boolean(model, key, options)
    if model.document is not before:
        store._render_held_document(model)
    return True
