"""LiveElement framework helpers.

Shared infrastructure for non-destructive element kinds that store
source inputs and evaluate them on demand. `CompoundShape` (defined
in `geometry.element`) is the first conformer; this module provides
the geometry-bridge helper (`element_to_polygon_set`), the boolean
dispatcher (`apply_operation`), bounds helper, and the evaluate
function that CompoundShape calls.

See `transcripts/BOOLEAN.md` § Live element framework.
"""

from __future__ import annotations

import math
from typing import TYPE_CHECKING

from algorithms.boolean import (
    PolyFillRule,
    PolygonSet,
    boolean_exclude,
    boolean_intersect,
    boolean_subtract,
    boolean_union,
    canonicalize,
)

if TYPE_CHECKING:
    from document.document import Document
    from geometry.element import (
        CompoundOperation,
        Element,
        ElementRef,
        ElementResolver,
        Transform,
    )


# Default geometric tolerance in points. Matches the Precision default
# in the Boolean Options dialog (BOOLEAN.md § Boolean Options dialog).
# Equals 0.01 mm.
DEFAULT_PRECISION: float = 0.0283


def element_to_polygon_set(elem: "Element", precision: float) -> PolygonSet:
    """Flatten a document element into a polygon set suitable for the
    boolean algorithm.

    Convenience wrapper that resolves no references (a NullResolver):
    existing call sites stay behavior-identical. See
    ``element_to_polygon_set_with`` for the resolver-aware form used
    when an element subtree may contain by-id references.

    - Rect / Polygon / Polyline / Circle / Ellipse: direct conversion.
      Polyline is implicitly closed for even-odd fill.
    - Group / Layer: the UNION of the children's regions, each through its
      own transform.
    - CompoundShape: recursively evaluate.
    - Reference: resolve target (through the resolver) and evaluate.
    - Path / TextPath: flatten Bezier commands to rings per subpath.
    - Line / Text: empty (zero area or glyph-outline flattening
      deferred to a font-outline pipeline).
    """
    from geometry.element import NullResolver

    return element_to_polygon_set_with(elem, precision, NullResolver(), set())


def element_to_polygon_set_with(
    elem: "Element",
    precision: float,
    resolver: "ElementResolver",
    visiting: set,
) -> PolygonSet:
    """Resolver-aware flattening. Identical to ``element_to_polygon_set``
    except by-id references resolve through ``resolver``, with
    ``visiting`` breaking cycles. Mirrors the Rust
    ``element_to_polygon_set_with``.
    """
    from geometry.element import (
        Circle,
        CompoundShape,
        Ellipse,
        FillRule,
        Group,
        Layer,
        Line,
        Path,
        Polygon,
        GeneratedElem,
        Polyline,
        Rect,
        RecordedElem,
        ReferenceElem,
        Text,
        TextPath,
        TransformedElem,
    )

    if isinstance(elem, Rect):
        return [[
            (elem.x, elem.y),
            (elem.x + elem.width, elem.y),
            (elem.x + elem.width, elem.y + elem.height),
            (elem.x, elem.y + elem.height),
        ]]
    if isinstance(elem, Polygon):
        return [list(elem.points)] if elem.points else []
    if isinstance(elem, Polyline):
        return [list(elem.points)] if elem.points else []
    if isinstance(elem, Circle):
        return [_circle_to_ring(elem.cx, elem.cy, elem.r, precision)]
    if isinstance(elem, Ellipse):
        return [_ellipse_to_ring(elem.cx, elem.cy, elem.rx, elem.ry, precision)]
    if isinstance(elem, (Group, Layer)):
        return _union_of_members(elem.children, precision, resolver, visiting)
    # ReferenceElem must precede CompoundShape: both are LiveElement, but
    # only CompoundShape carries operands. (They are unrelated leaf kinds,
    # so order is not strictly required, but the explicit case keeps the
    # dispatch parallel to the Rust LiveVariant match.)
    if isinstance(elem, ReferenceElem):
        return elem.evaluate_with(precision, resolver, visiting)
    # RecordedElem (RECORDED_ELEMENTS.md): replays its recipe against the
    # resolved inputs. A by-id LiveElement, like a reference.
    if isinstance(elem, RecordedElem):
        return elem.evaluate_with(precision, resolver, visiting)
    # GeneratedElem (CONCEPTS.md §6): evaluates its concept's generator,
    # resolved via the resolver's concept registry. Self-contained (no inputs).
    if isinstance(elem, GeneratedElem):
        return elem.evaluate_with(precision, resolver, visiting)
    if isinstance(elem, CompoundShape):
        return elem.evaluate_with(precision, resolver, visiting)
    if isinstance(elem, TransformedElem):
        return elem.evaluate_with(precision, resolver, visiting)
    if isinstance(elem, Path):
        # Carry the path's declared fill rule across the geometry boundary so
        # a nonzero path's middle does not come back as a hole under the
        # boolean layer's bare even-odd convention.
        rule = (
            PolyFillRule.NONZERO
            if elem.fill_rule == FillRule.NONZERO
            else PolyFillRule.EVENODD
        )
        return canonicalize(flatten_path_to_rings(elem.d), rule)
    if isinstance(elem, TextPath):
        # TextPath's `d` is a baseline, not a filled region, so no fill rule
        # is carried and its flattened rings stay bare.
        return flatten_path_to_rings(elem.d)
    # Line has zero area; Text glyph flattening deferred.
    if isinstance(elem, (Line, Text)):
        return []
    return []


def wear_one_frame(elems) -> bool:
    """Whether the elements' own points can be compared as they stand: every
    leaf wears the same transform, and no container adds one of its own.

    Then an operation may work on the points as stored
    (``leaves_polygon_set``) and its product wears that one transform. Mirrors
    the Rust ``wear_one_frame``.
    """
    from geometry.element import Group, Layer

    worn: list = []

    def agrees(e) -> bool:
        t = getattr(e, "transform", None)
        if isinstance(e, (Group, Layer)):
            return t is None and all(agrees(c) for c in e.children)
        worn.append(t)
        return worn[0] == t

    return all(agrees(e) for e in elems)


def leaves_polygon_set(elem: "Element", precision: float) -> PolygonSet:
    """The region of an element's leaves in the one frame they all wear
    (``wear_one_frame``): no transform is applied at any depth. Mirrors the
    Rust ``leaves_polygon_set``."""
    from geometry.element import Group, Layer

    if not isinstance(elem, (Group, Layer)):
        return element_to_polygon_set(elem, precision)
    rings: PolygonSet = []
    for i, child in enumerate(elem.children):
        leaves = leaves_polygon_set(child, precision)
        rings = leaves if i == 0 else boolean_union(rings, leaves)
    return rings


def element_to_placed_polygon_set(elem: "Element", precision: float) -> PolygonSet:
    """``element_to_placed_polygon_set_with``, resolving no references."""
    from geometry.element import NullResolver

    return element_to_placed_polygon_set_with(
        elem, precision, NullResolver(), set())


def element_to_placed_polygon_set_with(
    elem: "Element",
    precision: float,
    resolver: "ElementResolver",
    visiting: set,
) -> PolygonSet:
    """The element's region where its PARENT sees it: its own region carried
    through its transform.

    ``element_to_polygon_set`` answers in the element's own coordinates, where
    two elements wearing different transforms cannot be compared. Mirrors the
    Rust ``element_to_placed_polygon_set_with``.
    """
    rings = element_to_polygon_set_with(elem, precision, resolver, visiting)
    t = getattr(elem, "transform", None)
    return rings if t is None else map_polygon_set(rings, t)


#: What a compound shape's saved form means. 1: MAKE could copy its operands'
#: transform onto the wrapper, and the operands' own were not drawn. 2: each
#: operand is drawn through its own transform. A file that says nothing is 1.
COMPOUND_SCHEMA = 2


def without_carried_transform(worn, operands_worn):
    """The transform a compound shape saved under schema 1 wears under schema 2.

    MAKE used to put the operands' transform on the wrapper because the
    operands' own were not drawn; now they are, so it would count twice.
    ``worn`` is the wrapper's, ``operands_worn`` the operands' own in order, all
    as saved. Taken off where it can be told: the wrapper still wears exactly
    what the front operand wears, or every operand wears one transform and the
    wrapper was turned again after. Anything else is left. Mirrors the Rust
    ``without_carried_transform``.
    """
    front = operands_worn[-1] if operands_worn else None
    if worn is None or front is None:
        return worn
    if worn == front:
        return None
    back = front.inverse()
    if back is None or any(t != front for t in operands_worn):
        return worn
    return worn.multiply(back)


def map_polygon_set(rings: PolygonSet, t: "Transform") -> PolygonSet:
    """Every point of every ring through ``t``."""
    return [[t.apply_point(x, y) for x, y in ring] for ring in rings]


def _union_of_members(
    children,
    precision: float,
    resolver: "ElementResolver",
    visiting: set,
) -> PolygonSet:
    """A container's region: the UNION of its members' regions, each through the
    member's own transform.

    Mirrors Rust's ``union_of_members`` in ``jas_dioxus/src/geometry/live.rs``.
    Builds each member's set in order through ``element_to_placed_polygon_set_with``,
    returns ``[]`` for no member, and otherwise folds ``boolean_union``
    starting from the first member's own set so a one-member container is
    exactly its member's rings, unchanged.
    """
    if not children:
        return []
    acc = element_to_placed_polygon_set_with(
        children[0], precision, resolver, visiting)
    for child in children[1:]:
        acc = boolean_union(
            acc,
            element_to_placed_polygon_set_with(child, precision, resolver, visiting),
        )
    return acc


def apply_operation(
    op: "CompoundOperation", operand_sets: list[PolygonSet]
) -> PolygonSet:
    """Dispatch a boolean operation across an arbitrary number of
    operands. Binary ops fold left-to-right; SubtractFront consumes
    the last operand as the cutter and unions the remaining survivors
    after each has the cutter removed.
    """
    from geometry.element import CompoundOperation

    if not operand_sets:
        return []
    if op == CompoundOperation.UNION:
        result = operand_sets[0]
        for b in operand_sets[1:]:
            result = boolean_union(result, b)
        return result
    if op == CompoundOperation.INTERSECTION:
        result = operand_sets[0]
        for b in operand_sets[1:]:
            result = boolean_intersect(result, b)
        return result
    if op == CompoundOperation.SUBTRACT_FRONT:
        if len(operand_sets) < 2:
            return operand_sets[0]
        cutter = operand_sets[-1]
        survivors = operand_sets[:-1]
        acc: PolygonSet = []
        for s in survivors:
            acc = boolean_union(acc, boolean_subtract(s, cutter))
        return acc
    if op == CompoundOperation.EXCLUDE:
        result = operand_sets[0]
        for b in operand_sets[1:]:
            result = boolean_exclude(result, b)
        return result
    return []


def bounds_of_polygon_set(
    ps: PolygonSet,
) -> tuple[float, float, float, float]:
    """Tight bounding box of a polygon set. Returns (0, 0, 0, 0) for
    empty input.
    """
    min_x = math.inf
    min_y = math.inf
    max_x = -math.inf
    max_y = -math.inf
    for ring in ps:
        for x, y in ring:
            if x < min_x:
                min_x = x
            if y < min_y:
                min_y = y
            if x > max_x:
                max_x = x
            if y > max_y:
                max_y = y
    if not math.isfinite(min_x):
        return (0.0, 0.0, 0.0, 0.0)
    return (min_x, min_y, max_x - min_x, max_y - min_y)


# ── Reference resolution (REFERENCE_GRAPH.md Phase 1b) ─────────────


class DictResolver:
    """An ``ElementResolver`` backed by a flat id→element dict.

    Mirrors the Rust render-scoped ``RenderResolver`` reading a
    per-paint id→element index: a missing id resolves to ``None``
    (dangling, never an error). Built by ``resolver_from_document``;
    the canvas render builds one per paint and threads it through
    ``evaluate_with`` so by-id references resolve and draw.
    """

    def __init__(self, index: dict[str, "Element"]):
        self._index = index

    def resolve(self, ref: "ElementRef") -> "Element | None":
        return self._index.get(ref)

    def resolve_concept(self, concept_id: str):
        """Resolve a concept pack from the workspace registry (CONCEPTS.md §6) so
        a placed Generated instance evaluates its geometry on the render path.
        The loader import is lazy to keep this geometry module decoupled from the
        interpreter at load time. Mirrors the Rust ``RenderResolver`` reading the
        cached workspace; returns ``None`` when the concept is unknown.
        """
        from geometry.element import ConceptDef
        import os
        try:
            from workspace_interpreter.loader import load_workspace, concept as _concept
            ws_dir = os.path.join(
                os.path.dirname(__file__), "..", "..", "workspace")
            c = _concept(load_workspace(ws_dir), concept_id)
        except Exception:
            return None
        if c is None:
            return None
        return ConceptDef(
            generator=c["generator"], closed=bool(c.get("closed", True)))


def _collect_ref_ids(elem: "Element", out: dict[str, "Element"]) -> None:
    """Index ``elem`` (and its descendants) by stable id into ``out``.

    First-occurrence wins (the unique-id invariant means there are no
    collisions in practice; this just makes the build deterministic).
    Recurses through Group / Layer ``children``. Mirrors the Rust
    ``collect_ref_ids``.
    """
    eid = getattr(elem, "id", None)
    if eid is not None and eid not in out:
        out[eid] = elem
    children = getattr(elem, "children", None)
    if children is not None:
        for child in children:
            _collect_ref_ids(child, out)
    elif getattr(elem, "child", None) is not None:
        _collect_ref_ids(elem.child, out)


class DocResolver:
    """The resolver over a whole document, for a reader that may meet no live
    element: the index is built at the first question and kept for the rest.
    Mirrors Rust ``DocResolver``."""

    def __init__(self, doc: "Document"):
        self._doc, self._inner = doc, None

    def _built(self) -> DictResolver:
        if self._inner is None:
            self._inner = resolver_from_document(self._doc)
        return self._inner

    def resolve(self, ref: "ElementRef") -> "Element | None":
        return self._built().resolve(ref)

    def resolve_concept(self, concept_id: str):
        return self._built().resolve_concept(concept_id)


def resolver_from_document(doc: "Document") -> DictResolver:
    """Build an ``ElementResolver`` (id→element) from ``doc``.

    Indexes id-bearing descendants of every layer (which are the
    Phase-1 reference targets). Top-level layer ids are intentionally
    excluded — references target shapes, not layers — matching the
    Rust ``register_ref_index``. The canvas render rebuilds this each
    paint (the rebuild strategy; the persistent-incremental index is
    Phase 4, REFERENCE_GRAPH.md §2.4).

    Also indexes ``doc.symbols`` (SYMBOLS.md §2): each master is walked
    with the same operands-opaque discipline so a ``ReferenceElem``
    instance can resolve a master by its ``id``. Unlike layers, a
    master's OWN id is a valid target (a master is reached only through a
    reference), so each master is indexed directly (its own id +
    id-bearing descendants), not skipped like a top-level layer. Masters
    live off-canvas (not in ``layers``), so indexing them here makes them
    resolvable WITHOUT ever making them painted — the whole point of the
    off-canvas store. Masters are sorted by id before indexing so a
    duplicate-id master resolves deterministically (first-by-id wins),
    matching the §2 deterministic-order rule (the unique-id invariant
    means there are no collisions in a well-formed document).
    """
    index: dict[str, "Element"] = {}
    for layer in doc.layers:
        children = getattr(layer, "children", None)
        if children is not None:
            for child in children:
                _collect_ref_ids(child, index)
    sorted_masters = sorted(
        doc.symbols, key=lambda m: getattr(m, "id", None) or "")
    for master in sorted_masters:
        _collect_ref_ids(master, index)
    return DictResolver(index)


# ── Recorded recipe capture (RECORDED_ELEMENTS.md §1/§4) ──────────


def capture_recipe(segment):
    """Normalize a captured journal op-segment into a recorded recipe
    (RECORDED_ELEMENTS.md §1/§4): rewrite the captured ops into the
    input-addressed ``copy`` / ``translate`` form ``evaluate_with`` consumes,
    tracking the working set as recipe refs.

    Two captured shapes are accepted:

    **The id-primary family (OP_LOG.md §5 Fork 4 — the 3c-1 form, NO selection
    dependency).** When the segment is already id-primary, this is a PASS-THROUGH:
    every operand id is read DIRECTLY from the op's OWN PARAMS, never from a select
    op's selection-resolved ``targets``, so the recipe is independent of any
    document selection.

    - ``select_by_ids{ids}`` establishes the working set from its ``ids`` PARAM;
      it is NOT emitted (id-addressing replaces selection).
    - ``copy_by_ids{from, dx, dy}`` emits ``copy{from, dx, dy}`` (source = its
      ``from`` PARAM) and rebinds the working set to the produced ``$n`` handles.
    - ``move_by_ids{ids, dx, dy}`` emits ``translate{ids, dx, dy}`` on the working
      set (which, after a copy, is the produced ``$n`` handles — so a "copy then
      move the copy" demonstration replays without ever naming the id-less copy).

    **The legacy selection-relative family (OP_LOG.md §7 — kept verbatim).** A
    ``select_rect`` / ``select`` op establishes the working set from its resolved
    ``targets``; ``copy_selection`` -> ``copy``, ``move_selection`` ->
    ``translate``. This bridge stays for the selection-relative corpus; the
    id-primary path above does NOT route through it.

    Ops outside the replay-safe subset are dropped. The recipe's non-``$`` refs
    are the **inputs** — the elements it rebinds by stable id (the deterministic
    MVP rule; no AI fitter). Returns ``(recipe, input_ids)`` as a
    (list[PrimitiveOp], list[str]); the caller wraps them in a ``RecordedElem``.
    Mirrors the Rust ``capture_recipe``.
    """
    from document.op_log import PrimitiveOp

    def _num(params: dict, k: str) -> float:
        val = params.get(k)
        return float(val) if isinstance(val, (int, float)) else 0.0

    def _str_ids(params: dict, k: str) -> list[str]:
        v = params.get(k)
        if isinstance(v, list):
            return [x for x in v if isinstance(x, str)]
        return []

    working: list[str] = []
    recipe: list[PrimitiveOp] = []
    counter = 0
    for op in segment:
        # ── id-primary family: operands from PARAMS (no selection dep) ──
        if op.op == "select_by_ids":
            working = _str_ids(op.params, "ids")
        elif op.op == "copy_by_ids":
            dx, dy = _num(op.params, "dx"), _num(op.params, "dy")
            from_ids = _str_ids(op.params, "from")
            recipe.append(PrimitiveOp(
                op="copy",
                params={"from": from_ids, "dx": dx, "dy": dy},
                targets=[]))
            produced = []
            for _ in from_ids:
                produced.append(f"${counter}")
                counter += 1
            working = produced
        elif op.op == "move_by_ids":
            dx, dy = _num(op.params, "dx"), _num(op.params, "dy")
            # The working set is the produced ``$n`` handles after a copy, or the
            # op's own ``ids`` PARAM when it stands alone (a bare id-primary move).
            if not working:
                working = _str_ids(op.params, "ids")
            recipe.append(PrimitiveOp(
                op="translate",
                params={"ids": list(working), "dx": dx, "dy": dy},
                targets=[]))
        # ── legacy selection-relative family (kept verbatim) ──
        elif op.op in ("select_rect", "select"):
            working = list(op.targets)
        elif op.op == "copy_selection":
            dx, dy = _num(op.params, "dx"), _num(op.params, "dy")
            recipe.append(PrimitiveOp(
                op="copy",
                params={"from": list(working), "dx": dx, "dy": dy},
                targets=[]))
            produced = []
            for _ in working:
                produced.append(f"${counter}")
                counter += 1
            working = produced
        elif op.op == "move_selection":
            dx, dy = _num(op.params, "dx"), _num(op.params, "dy")
            recipe.append(PrimitiveOp(
                op="translate",
                params={"ids": list(working), "dx": dx, "dy": dy},
                targets=[]))
        # Else: outside the replay-safe subset — dropped.

    # Inputs = the distinct non-``$`` refs the recipe rebinds, first-seen order.
    inputs: list[str] = []
    for op in recipe:
        for key in ("from", "ids"):
            arr = op.params.get(key)
            if isinstance(arr, list):
                for r in arr:
                    if (isinstance(r, str) and not r.startswith("$")
                            and r not in inputs):
                        inputs.append(r)
    return recipe, inputs


# ── Internal helpers ──────────────────────────────────────────────


def _segments_for_arc(radius: float, precision: float) -> int:
    """Number of segments to approximate a circle of the given radius
    so the max perpendicular distance to the true arc is at most
    `precision`. Error per segment ≈ r(1 − cos(π/n)); solving for n
    yields n ≥ π·√(r / (2·precision)).
    """
    if radius <= 0.0 or precision <= 0.0:
        return 32
    n = math.ceil(math.pi * math.sqrt(radius / (2.0 * precision)))
    return max(n, 8)


def _circle_to_ring(
    cx: float, cy: float, r: float, precision: float
) -> list[tuple[float, float]]:
    n = _segments_for_arc(r, precision)
    return [
        (cx + r * math.cos(2.0 * math.pi * i / n),
         cy + r * math.sin(2.0 * math.pi * i / n))
        for i in range(n)
    ]


def _ellipse_to_ring(
    cx: float, cy: float, rx: float, ry: float, precision: float
) -> list[tuple[float, float]]:
    n = _segments_for_arc(max(rx, ry), precision)
    return [
        (cx + rx * math.cos(2.0 * math.pi * i / n),
         cy + ry * math.sin(2.0 * math.pi * i / n))
        for i in range(n)
    ]


def flatten_path_to_rings(d) -> PolygonSet:
    """Flatten path commands into one ring per subpath. MoveTo starts
    a new ring; ClosePath finalizes the current ring. Open subpaths
    are finalized at the next MoveTo or end-of-commands. Rings with
    fewer than 3 points are dropped.

    Exposed so path_ops can bridge PathCommand lists into the boolean
    module's PolygonSet shape, per BLOB_BRUSH_TOOL.md Commit pipeline.
    """
    from geometry.element import (
        ArcTo,
        ClosePath,
        CurveTo,
        LineTo,
        MoveTo,
        QuadTo,
        SmoothCurveTo,
        SmoothQuadTo,
    )

    rings: PolygonSet = []
    cur: list[tuple[float, float]] = []
    cx = cy = 0.0
    FLATTEN_STEPS = 20

    def flush():
        nonlocal cur
        if len(cur) >= 3:
            rings.append(cur)
        cur = []

    for cmd in d:
        if isinstance(cmd, MoveTo):
            flush()
            cur.append((cmd.x, cmd.y))
            cx, cy = cmd.x, cmd.y
        elif isinstance(cmd, LineTo):
            cur.append((cmd.x, cmd.y))
            cx, cy = cmd.x, cmd.y
        elif isinstance(cmd, CurveTo):
            for i in range(1, FLATTEN_STEPS + 1):
                t = i / FLATTEN_STEPS
                mt = 1.0 - t
                px = (mt ** 3 * cx + 3.0 * mt ** 2 * t * cmd.x1
                      + 3.0 * mt * t ** 2 * cmd.x2 + t ** 3 * cmd.x)
                py = (mt ** 3 * cy + 3.0 * mt ** 2 * t * cmd.y1
                      + 3.0 * mt * t ** 2 * cmd.y2 + t ** 3 * cmd.y)
                cur.append((px, py))
            cx, cy = cmd.x, cmd.y
        elif isinstance(cmd, QuadTo):
            for i in range(1, FLATTEN_STEPS + 1):
                t = i / FLATTEN_STEPS
                mt = 1.0 - t
                px = mt ** 2 * cx + 2.0 * mt * t * cmd.x1 + t ** 2 * cmd.x
                py = mt ** 2 * cy + 2.0 * mt * t * cmd.y1 + t ** 2 * cmd.y
                cur.append((px, py))
            cx, cy = cmd.x, cmd.y
        elif isinstance(cmd, ClosePath):
            flush()
        elif isinstance(cmd, (SmoothCurveTo, SmoothQuadTo, ArcTo)):
            # Approximate as line-to-endpoint, matching existing
            # flatten_path_commands behavior.
            cur.append((cmd.x, cmd.y))
            cx, cy = cmd.x, cmd.y
    flush()
    return rings
