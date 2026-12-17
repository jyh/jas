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
    from algorithms.boolean import (
        boolean_exclude,
        boolean_intersect,
        boolean_subtract,
        boolean_union,
    )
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
    from geometry.live import (
        element_to_placed_polygon_set,
        element_to_polygon_set,
        map_polygon_set,
        wear_one_frame,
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

    # Operands that all wear one transform are combined in their own points,
    # and the product wears it. Otherwise each is placed in the parent's space
    # first, and every output is carried back through what it wears, below.
    one_frame = wear_one_frame(elements)

    def operand_set(e):
        if one_frame:
            return element_to_polygon_set(e, precision)
        return element_to_placed_polygon_set(e, precision)

    if op_name in ("union", "intersection", "exclude"):
        operand_sets = [operand_set(e) for e in elements]
        fold_fn = {
            "union": boolean_union,
            "intersection": boolean_intersect,
            "exclude": boolean_exclude,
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
        cutter = operand_set(elements[-1])
        for survivor in elements[:-1]:
            survivor_set = operand_set(survivor)
            if op_name == "crop":
                result = boolean_intersect(survivor_set, cutter)
            else:
                result = boolean_subtract(survivor_set, cutter)
            outputs.append((
                result,
                _resolved_fill(survivor),
                _resolved_stroke(survivor),
                _source_common(survivor),
                _resolved_stroke_profile(survivor),
            ))
    elif op_name == "subtract_back":
        cutter = operand_set(elements[0])
        for survivor in elements[1:]:
            survivor_set = operand_set(survivor)
            result = boolean_subtract(survivor_set, cutter)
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
            op_set = operand_set(op_elem)
            new_acc: list[tuple[list, int]] = []
            remaining = list(op_set)
            for existing_region, existing_idx in accumulator:
                overlap = boolean_intersect(existing_region, op_set)
                if overlap:
                    new_acc.append((overlap, i))
                non_overlap = boolean_subtract(existing_region, op_set)
                if non_overlap:
                    new_acc.append((non_overlap, existing_idx))
                remaining = boolean_subtract(remaining, existing_region)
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
        operand_sets = [operand_set(e) for e in elements]
        trimmed: list[tuple[list, Any, Any, int]] = []
        for i in range(len(elements)):
            region = list(operand_sets[i])
            for later in operand_sets[i + 1:]:
                region = boolean_subtract(region, later)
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
                            merged = boolean_union(merged, trimmed[j][0])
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
        if not one_frame and common.transform is not None:
            back = common.transform.inverse()
            if back is None:
                common.transform = None
            else:
                kept = map_polygon_set(kept, back)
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


def _run_on_store(store, fn: Callable[[Any], None]) -> None:
    """Run ``fn(model)`` against ``store``'s held Model and re-render
    ``store._document`` only when the document changed."""
    if store._document is None:
        return
    model = store._held_model()
    before = model.document
    fn(model)
    if model.document is not before:
        store._render_held_document(model)


def run_destructive_boolean_on_store(store, key: str) -> bool:
    """Effect-runner entry point: run ``key`` against ``store``'s held Model
    with ``BooleanOptions.from_store(store)`` and re-render ``store._document``
    when the document changed."""
    op_name = destructive_op_name(key)
    if op_name is None:
        return False
    _run_on_store(
        store,
        lambda model: run_destructive_boolean(
            model, key, BooleanOptions.from_store(store)
        ),
    )
    return True


# ---------------------------------------------------------------------------
# Compound shapes: Make, Release, Expand, and Repeat (G77)
# Mirrors Rust's `boolean_host.rs`, `Controller::make_compound_shape_with_op`,
# `release_compound_shape`, `expand_compound_shape_minting`, and
# `panel_behavior.rs`.
# ---------------------------------------------------------------------------

#: The four compound-creating Boolean effect keys, in Rust's ``boolean_host::KEYS``
#: order.
COMPOUND_BOOLEAN_OPS: tuple[str, ...] = (
    "boolean_union_compound",
    "boolean_subtract_front_compound",
    "boolean_intersection_compound",
    "boolean_exclude_compound",
)

#: All fourteen Boolean panel effect keys hosted by ``run_boolean``, mirroring
#: Rust's ``boolean_host::KEYS``.
BOOLEAN_KEYS: tuple[str, ...] = (
    DESTRUCTIVE_BOOLEAN_OPS + COMPOUND_BOOLEAN_OPS + ("expand_compound_shape",)
)

_COMPOUND_OP_NAMES: dict[str, str] = {
    "boolean_union_compound": "union",
    "boolean_subtract_front_compound": "subtract_front",
    "boolean_intersection_compound": "intersection",
    "boolean_exclude_compound": "exclude",
}


def compound_operation(key: str):
    """Return the ``CompoundOperation`` named by a ``boolean_<op>_compound``
    effect key, else ``None``. Mirrors Rust's ``BooleanKey::from_key``
    ``Compound`` arm."""
    name = _COMPOUND_OP_NAMES.get(key)
    if name is None:
        return None
    from geometry.element import CompoundOperation

    return CompoundOperation(name)


def make_compound_shape(model, operation=None) -> None:
    """Make a live compound shape from ``model``'s current selection using
    ``operation`` (``None`` defaults to ``CompoundOperation.UNION``).

    Mirrors Rust's ``Controller::make_compound_shape_with_op`` in
    ``jas_dioxus/src/document/controller.rs`` line for line: requires at least
    two selected siblings; takes the frontmost operand's resolved fill,
    resolved stroke, composed opacity, own blend mode, and a unanimous
    transform (else ``None``) with fresh id and no mask (EDIT_SEMANTICS_FREEZE
    §3.4); keeps operands untouched in path order; inserts at the first path
    and selects the new compound.
    """
    from document.controller import _insert_element_at
    from document.document import ElementSelection, Selection
    from geometry.element import BlendMode, CompoundOperation, CompoundShape

    if operation is None:
        operation = CompoundOperation.UNION

    doc = model.document
    if not doc.selection:
        return
    paths = sorted(tuple(es.path) for es in doc.selection)
    if len(paths) < 2 or not paths[0]:
        return
    parent = paths[0][:-1]
    if not all(len(p) == len(paths[0]) and p[:-1] == parent for p in paths):
        return

    elements = []
    for p in paths:
        elem = doc.get_element_opt(p)
        if elem is None:
            return
        elements.append(elem)

    frontmost = elements[-1]
    fill = _resolved_fill(frontmost)
    stroke = _resolved_stroke(frontmost)
    first_transform = getattr(elements[0], "transform", None)
    unanimous_transform = (
        first_transform
        if all(getattr(e, "transform", None) == first_transform for e in elements)
        else None
    )
    compound = CompoundShape(
        operation=operation,
        operands=tuple(elements),
        fill=fill,
        stroke=stroke,
        opacity=_resolved_opacity(frontmost),
        blend_mode=getattr(frontmost, "blend_mode", BlendMode.NORMAL),
        transform=unanimous_transform,
    )

    new_doc = doc
    for p in reversed(paths):
        new_doc = new_doc.delete_element(p)
    insert_path = paths[0]
    new_doc = _insert_element_at(new_doc, insert_path, compound)
    new_doc = dataclasses.replace(
        new_doc, selection=Selection.of([ElementSelection.all(insert_path)])
    )
    model.edit_document(new_doc)


def release_compound_shape(model) -> None:
    """Release every compound shape reached by ``model``'s selection (through
    groups and layers, never into a compound), replacing each in its own parent
    at its own index with its operands and selecting the released operands.

    Mirrors Rust's ``Controller::release_compound_shape`` in
    ``jas_dioxus/src/document/controller.rs`` line for line.
    """
    from document.controller import _insert_element_at
    from document.document import ElementSelection, Selection
    from geometry.element import CompoundShape, Group, Layer

    doc = model.document
    if not doc.selection:
        return

    def _collect_compounds(
        elem, path: tuple[int, ...], out: list[tuple[int, ...]]
    ) -> None:
        if isinstance(elem, CompoundShape):
            out.append(path)
        elif isinstance(elem, (Group, Layer)):
            for i, child in enumerate(elem.children):
                _collect_compounds(child, path + (i,), out)

    cs_paths: list[tuple[int, ...]] = []
    for es in doc.selection:
        p = tuple(es.path)
        elem = doc.get_element_opt(p)
        if elem is not None:
            _collect_compounds(elem, p, cs_paths)
    if not cs_paths:
        return
    cs_paths = sorted(set(cs_paths))

    orig_doc = doc
    new_doc = doc
    for cs_path in reversed(cs_paths):
        cs_elem = new_doc.get_element_opt(cs_path)
        if not isinstance(cs_elem, CompoundShape):
            continue
        operands = cs_elem.operands
        new_doc = new_doc.delete_element(cs_path)
        if len(cs_path) >= 2:
            parent = cs_path[:-1]
            last = cs_path[-1]
            for j, op in enumerate(operands):
                new_doc = _insert_element_at(new_doc, parent + (last + j,), op)

    def _operand_count(p: tuple[int, ...]) -> int | None:
        elem = orig_doc.get_element_opt(p)
        if isinstance(elem, CompoundShape):
            return len(elem.operands)
        return None

    new_selection: list[ElementSelection] = []
    for k, cs_path in enumerate(cs_paths):
        n = _operand_count(cs_path)
        if n is None or len(cs_path) < 2:
            continue
        parent = cs_path[:-1]
        last = cs_path[-1]
        offset = sum(
            m - 1
            for p in cs_paths[:k]
            if len(p) == len(cs_path) and p[:-1] == parent
            for m in (_operand_count(p),)
            if m is not None
        )
        first = last + offset
        for j in range(n):
            path = parent + (first + j,)
            if new_doc.get_element_opt(path) is not None:
                new_selection.append(ElementSelection.all(path))
    new_doc = dataclasses.replace(new_doc, selection=Selection.of(new_selection))
    model.edit_document(new_doc)


def expand_compound_shape(model, mint: Callable[[], str] | None = None) -> None:
    """Expand every selected compound shape into static ``Polygon`` element(s)
    derived from its evaluated geometry, minting fresh unique ids when an
    expansion splits into two or more rings (aborting the whole edit on a
    failed mint).

    Mirrors Rust's ``Controller::expand_compound_shape_minting`` in
    ``jas_dioxus/src/document/controller.rs`` line for line (including its
    ``LiveElement`` population and layer-level insertion at ``cs_path[1]``).
    """
    from document.artboard import generate_element_id
    from document.controller import element_ids
    from document.document import ElementSelection, Selection
    from geometry.element import CompoundShape, LiveElement
    from geometry.live import DEFAULT_PRECISION as LIVE_DEFAULT_PRECISION

    id_mint = mint if mint is not None else generate_element_id

    doc = model.document
    if not doc.selection:
        return
    cs_paths: list[tuple[int, ...]] = []
    for es in doc.selection:
        p = tuple(es.path)
        elem = doc.get_element_opt(p)
        if isinstance(elem, LiveElement):
            cs_paths.append(p)
    if not cs_paths:
        return
    cs_paths.sort()

    orig_doc = doc
    new_doc = doc
    expanded_counts: list[int] = []
    existing_ids = element_ids(orig_doc)

    for cs_path in reversed(cs_paths):
        cs_elem = new_doc.get_element_opt(cs_path)
        if cs_elem is None:
            expanded_counts.append(0)
            continue
        if not isinstance(cs_elem, CompoundShape):
            expanded_counts.append(0)
            continue
        expanded = cs_elem.expand(LIVE_DEFAULT_PRECISION)
        if len(expanded) > 1:
            ids: list[str] = []
            for _ in range(len(expanded)):
                minted = _mint_one_unique_id(existing_ids, id_mint)
                if minted is None:
                    return
                ids.append(minted)
            expanded = [
                dataclasses.replace(frag, id=fid)
                for frag, fid in zip(expanded, ids)
            ]
        expanded_counts.append(len(expanded))
        new_doc = new_doc.delete_element(cs_path)
        if len(cs_path) >= 2:
            layer_idx = cs_path[0]
            child_idx = cs_path[1]
            layer = new_doc.layers[layer_idx]
            children = list(layer.children)
            for j, poly in enumerate(expanded):
                insert_idx = child_idx + j
                if insert_idx <= len(children):
                    children.insert(insert_idx, poly)
                else:
                    children.append(poly)
            new_layer = dataclasses.replace(layer, children=tuple(children))
            new_layers = (
                new_doc.layers[:layer_idx]
                + (new_layer,)
                + new_doc.layers[layer_idx + 1:]
            )
            new_doc = dataclasses.replace(new_doc, layers=new_layers)

    expanded_counts.reverse()

    new_selection: list[ElementSelection] = []
    offset = 0
    for cs_path, n in zip(cs_paths, expanded_counts):
        if len(cs_path) >= 2:
            layer_idx = cs_path[0]
            child_idx = cs_path[1] + offset
            for j in range(n):
                if child_idx + j >= 0:
                    path = (layer_idx, child_idx + j)
                    if new_doc.get_element_opt(path) is not None:
                        new_selection.append(ElementSelection.all(path))
        offset += n - 1
    new_doc = dataclasses.replace(new_doc, selection=Selection.of(new_selection))
    model.edit_document(new_doc)


def run_boolean(
    model,
    key: str,
    options: BooleanOptions | None = None,
    mint: Callable[[], str] | None = None,
) -> bool:
    """Run any of the fourteen Boolean panel effect keys on ``model``.

    Mirrors Rust's ``boolean_host::run`` in
    ``jas_dioxus/src/interpreter/boolean_host.rs``. Returns ``False`` for any
    key this module does not host.
    """
    if destructive_op_name(key) is not None:
        return run_destructive_boolean(model, key, options, mint=mint)
    op = compound_operation(key)
    if op is not None:
        make_compound_shape(model, op)
        return True
    if key == "expand_compound_shape":
        expand_compound_shape(model, mint=mint)
        return True
    return False


def run_boolean_on_store(store, key: str) -> bool:
    """Effect-runner entry point for the fourteen Boolean panel keys."""
    if key not in BOOLEAN_KEYS:
        return False
    _run_on_store(
        store,
        lambda model: run_boolean(model, key, BooleanOptions.from_store(store)),
    )
    return True


def make_compound_shape_on_store(store) -> None:
    """Effect-runner entry point for ``make_compound_shape`` (panel menu)."""
    _run_on_store(store, make_compound_shape)


def release_compound_shape_on_store(store) -> None:
    """Effect-runner entry point for ``release_compound_shape`` (panel menu)."""
    _run_on_store(store, release_compound_shape)


def repeat_boolean_operation_on_store(store) -> None:
    """Effect-runner entry point for ``repeat_boolean_operation`` (panel menu).

    Mirrors Rust's ``panel_behavior.rs`` arm: reads ``state.last_boolean_op``,
    checks that ``boolean_<last>`` names a destructive or compound key, and
    runs it; a null or non-repeatable value is a no-op.
    """
    last = store.get("last_boolean_op")
    if not isinstance(last, str):
        return
    op_key = f"boolean_{last}"
    if destructive_op_name(op_key) is None and compound_operation(op_key) is None:
        return
    run_boolean_on_store(store, op_key)
