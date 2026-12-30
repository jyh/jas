"""Immutable document model.

A Document is an ordered list of Layers.

Elements within the document are identified by their path: a tuple of integer
indices tracing the route from the document's layer list to the element.
For example, path (0, 2) means layer 0, child 2.  Path (1,) means layer 1
itself.  This allows selections and updates without requiring element identity.
"""

from __future__ import annotations

import dataclasses
from collections.abc import Iterable
from dataclasses import dataclass, field
from typing import TypeVar

from geometry.element import Element, Group, Layer, box_in_parent
from document.artboard import Artboard, ArtboardOptions
from document.document_setup import DocumentSetup
from document.print_preferences import PrintPreferences

_G = TypeVar("_G", bound=Group)


def _default_artboard_options() -> ArtboardOptions:
    return ArtboardOptions()


def _default_document_setup() -> DocumentSetup:
    return DocumentSetup()


def _default_print_preferences() -> PrintPreferences:
    return PrintPreferences()

# A path identifies an element by its position in the document tree.
# Each integer is a child index at that level of the tree.
# (0,) -> layers[0]  (a Layer)
# (0, 2) -> layers[0].children[2]
# (0, 2, 1) -> layers[0].children[2].children[1]  (inside a group)
ElementPath = tuple[int, ...]


@dataclass(frozen=True)
class SortedCps:
    """Sorted, de-duplicated tuple of control-point indices.

    Invariant: the backing tuple is sorted ascending and contains no
    duplicates. All constructors and operations preserve it, so callers
    can rely on deterministic iteration order.
    """
    _indices: tuple[int, ...] = ()

    @staticmethod
    def from_iter(it: Iterable[int]) -> "SortedCps":
        return SortedCps(tuple(sorted(set(int(i) for i in it))))

    @staticmethod
    def single(i: int) -> "SortedCps":
        return SortedCps((int(i),))

    def __contains__(self, i: int) -> bool:
        # Linear scan is fine for the small sets we deal with; the
        # invariant guarantees the result is the same as binary search.
        return int(i) in self._indices

    def __iter__(self):
        return iter(self._indices)

    def __len__(self) -> int:
        return len(self._indices)

    def __bool__(self) -> bool:
        return bool(self._indices)

    def insert(self, i: int) -> "SortedCps":
        """Return a new SortedCps with `i` added; no-op if already present."""
        if int(i) in self._indices:
            return self
        return SortedCps.from_iter(self._indices + (int(i),))

    def symmetric_difference(self, other: "SortedCps") -> "SortedCps":
        return SortedCps.from_iter(set(self._indices) ^ set(other._indices))


@dataclass(frozen=True)
class _SelectionAll:
    """Marker for `SelectionKind.ALL` — every CP of the element selected."""
    pass


@dataclass(frozen=True)
class _SelectionPartial:
    """Subset of CPs selected (Partial Selection)."""
    cps: SortedCps


# Sum type: either `.all` or `.partial(SortedCps)`. We use a tagged
# dataclass pair instead of a true Enum so SortedCps payloads are easy
# to construct and pattern-match with `isinstance` checks.
SelectionKind = _SelectionAll | _SelectionPartial


def selection_all() -> SelectionKind:
    """Return the singleton `.all` selection kind."""
    return _SelectionAll()


def selection_partial(cps: Iterable[int]) -> SelectionKind:
    """Return a `.partial(SortedCps)` selection kind from any iterable."""
    return _SelectionPartial(SortedCps.from_iter(cps))


def selection_kind_contains(kind: SelectionKind, i: int) -> bool:
    """True if CP index `i` is selected. `.all` contains every index."""
    if isinstance(kind, _SelectionAll):
        return True
    return int(i) in kind.cps


def selection_kind_count(kind: SelectionKind, total: int) -> int:
    """Number of selected CPs. The caller supplies `total` so `.all` can answer."""
    if isinstance(kind, _SelectionAll):
        return total
    return len(kind.cps)


def selection_kind_is_all(kind: SelectionKind, total: int) -> bool:
    """True when every CP of an element with `total` CPs is selected."""
    if isinstance(kind, _SelectionAll):
        return True
    return len(kind.cps) == total


def selection_kind_to_sorted(kind: SelectionKind, total: int) -> SortedCps:
    """Materialize an explicit SortedCps for an element with `total` CPs."""
    if isinstance(kind, _SelectionAll):
        return SortedCps.from_iter(range(total))
    return kind.cps


# Per-element selection state: either the element is fully selected
# (`.all`) or only a subset of its control points are selected
# (`.partial`).  Hash/equality is by path only so that a frozenset
# behaves as a path-keyed collection.
@dataclass(frozen=True, eq=False)
class ElementSelection:
    path: ElementPath
    kind: SelectionKind = field(default_factory=selection_all)

    @staticmethod
    def all(path: ElementPath) -> "ElementSelection":
        return ElementSelection(path=path, kind=selection_all())

    @staticmethod
    def partial(path: ElementPath, cps: Iterable[int]) -> "ElementSelection":
        return ElementSelection(path=path, kind=selection_partial(cps))

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, ElementSelection):
            return NotImplemented
        return self.path == other.path

    def __hash__(self) -> int:
        return hash(self.path)

class Selection(tuple):
    """The document selection: an ORDERED, immutable sequence of
    ``ElementSelection`` entries (D6, LAYER_STRUCTURE.md, ruled 2026-07-28:
    an ordered array, the same representation in every port, as Rust's
    ``Vec`` and JasSwift's array). It APPENDS in the order entries were
    added and the canonical JSON emits that order.

    It does NOT deduplicate, as the ports' arrays do not: an insertion site
    owes its own guard (D6's "migration hazard"), and a missing guard shows
    as a doubled entry in every golden. Until 2026-11-09 this was a
    ``frozenset``, which deduplicated for free and could hold no order.

    Membership (``in``) is by PATH, through ``ElementSelection.__eq__``.
    The set operators keep the LEFT operand's order and append the right
    operand's new entries in its own iteration order; a right operand that
    is a plain set has none, so it is taken in path order. Comparing with a
    plain set or frozenset compares MEMBERSHIP only, because a set states no
    order and such a comparison never claimed one; two selections compare
    in order, as two ``Vec``s do.
    """

    __slots__ = ()

    @staticmethod
    def of(entries: Iterable["ElementSelection"]) -> "Selection":
        """``entries`` as a Selection: a sequence keeps its order and an
        unordered set is taken in path order (the only order it can have)."""
        if isinstance(entries, Selection):
            return entries
        if isinstance(entries, (set, frozenset)):
            # getattr: a few legacy tests store bare paths in a set; they
            # order by the path itself.
            return Selection(sorted(entries, key=lambda e: getattr(e, "path", e)))
        return Selection(entries)

    def outermost(self) -> "Selection":
        """This selection without the entries whose ancestor is in it too: to
        select a container is to select what is in it, so the outermost entry
        stands for both, and an operation that goes entry by entry reaches
        nothing twice (LAYER_STRUCTURE.md, 16.4). What stays keeps its order.
        Rust ``outermost``, JasSwift ``outermost``."""
        paths = {es.path for es in self}
        return Selection(es for es in self
                         if not any(es.path[:n] in paths for n in range(1, len(es.path))))

    def _merged(self, other) -> "Selection":
        tail = Selection.of(other)
        return Selection(tuple(self) + tuple(e for e in tail if e not in self))

    def __or__(self, other) -> "Selection":
        return self._merged(other)

    __ror__ = None  # a set on the left has no order to keep; build a Selection first

    def union(self, *others) -> "Selection":
        out = self
        for o in others:
            out = out._merged(o)
        return out

    def __sub__(self, other) -> "Selection":
        drop = set(Selection.of(other))
        return Selection(e for e in self if e not in drop)

    def difference(self, *others) -> "Selection":
        out = self
        for o in others:
            out = out - o
        return out

    def __and__(self, other) -> "Selection":
        keep = set(Selection.of(other))
        return Selection(e for e in self if e in keep)

    def __eq__(self, other: object) -> bool:
        if isinstance(other, (set, frozenset)):
            return len(set(self)) == len(self) and set(self) == other
        if isinstance(other, tuple):
            return tuple.__eq__(self, other)
        return NotImplemented

    def __ne__(self, other: object) -> bool:
        r = self.__eq__(other)
        return r if r is NotImplemented else not r

    __hash__ = tuple.__hash__

    def __add__(self, other) -> "Selection":
        return Selection(tuple(self) + tuple(other))

    def __repr__(self) -> str:
        return f"Selection({list(self)!r})"


@dataclass(frozen=True)
class Document:
    """A document consisting of an ordered list of layers, a selection,
    a list of artboards (ARTBOARDS.md), and document-global artboard
    options."""
    layers: tuple[Layer, ...] = (Layer(name="Layer"),)
    # Off-canvas master store for Symbols (SYMBOLS.md §2, Fork S1). Each
    # master is a plain Element keyed by its `id`; instances are
    # ReferenceElems targeting a master id. AUTHORITATIVE document data
    # (unlike the derived dependency index), so it IS part of equality and
    # every codec. It is NOT in `layers`, so render and hit-test never touch
    # it (masters are never painted). Storage order is unconstrained, but it
    # MUST be emitted sorted-by-id at every order-dependent site (codecs,
    # resolver, index) per §2 deterministic order.
    symbols: tuple[Element, ...] = ()
    selected_layer: int = 0
    selection: Selection = Selection()
    artboards: tuple = ()
    artboard_options: "ArtboardOptions" = field(
        default_factory=lambda: _default_artboard_options()
    )
    document_setup: "DocumentSetup" = field(
        default_factory=lambda: _default_document_setup()
    )
    print_preferences: "PrintPreferences" = field(
        default_factory=lambda: _default_print_preferences()
    )
    # THE PASTE RUN (LAYER_STRUCTURE.md section 14): ``(payload, count)`` of
    # the consecutive offset pastes that have landed, or None. The ports keep
    # it on the Model and put it in the undo Checkpoint; the reference keeps
    # it HERE because undo and redo restore Documents, so the run rides undo
    # exactly as it does there, with no second stack to keep in step. It is
    # view state, not document data: never serialized, and outside equality.
    # A fresh Document (file open, parse, decode) starts with no run, as a
    # new Model does in the ports.
    paste_run: tuple[str, int] | None = field(default=None, compare=False)

    def __post_init__(self) -> None:
        # D6: the selection is ordered. A caller that still hands over a set
        # (the representation before 2026-11-09) gets it in PATH order, which
        # is exactly what the serializer emitted for it then, so a site that
        # has not been migrated behaves as it did; an ordered site keeps its
        # order. Any other iterable is taken as given.
        if not isinstance(self.selection, Selection):
            object.__setattr__(self, "selection", Selection.of(self.selection))

    def get_element_selection(self, path: ElementPath) -> ElementSelection | None:
        """Return the ElementSelection for the given path, or None."""
        for es in self.selection:
            if es.path == path:
                return es
        return None

    def selected_paths(self) -> frozenset[ElementPath]:
        """Return the set of all element paths in the selection."""
        return frozenset(es.path for es in self.selection)

    def _resolved_bounds(
        self, node: Element, resolver_box: list
    ) -> tuple[float, float, float, float] | None:
        """Resolve ``node``'s bounding box, or ``None`` when it occupies nothing.

        Mirrors Rust's ``geometry::element::resolved_bounds_with`` (with the
        ``Element::bounds`` leaf):
        - A live copy answers with what it draws (``ReferenceElem.drawn``).
        - A ``TransformedElem`` resolves its child's bounds and boxes them
          through ``child_to_wrapper()`` so non-polygon children such as
          ``Text`` and ``Line`` keep their bounding box under a scale wrapper.
        - Any other live element with ``evaluate_with`` (including
          ``CompoundShape``, whose operands may hold a live copy) evaluates
          with the document's resolver (built lazily once per ``bounds()``
          call) and returns the bounding box of its points, or ``None`` when
          there are none.
        - A ``Group`` (and so a ``Layer``) unions its children's boxes without
          applying transforms, skipping ``None``s, and returns ``None`` when
          none occupies anything.
        - Any other element returns its own ``bounds()``.
        """
        from geometry.element import ReferenceElem, TransformedElem, Within, aabb_through
        from geometry.live import DEFAULT_PRECISION, resolver_from_document

        # Iterative post-order evaluation so deep group/reference chains
        # (Row 574) never overflow Python's recursion limit.
        stack: list = []
        result_stack: list[tuple[float, float, float, float] | None] = []

        def _push_node(cur, cur_resolver, depth: int) -> None:
            while True:
                if isinstance(cur, ReferenceElem):
                    if cur_resolver is None:
                        if resolver_box[0] is None:
                            resolver_box[0] = resolver_from_document(self)
                        cur_resolver = resolver_box[0]
                    if depth >= 64:
                        result_stack.append(None)
                        return
                    original = cur.drawn(cur_resolver)
                    if original is None:
                        result_stack.append(None)
                        return
                    stack.append(("ref", original, None, None, None, depth))
                    cur_resolver = Within(cur_resolver, cur.target)
                    cur = original
                    depth += 1
                    continue
                if isinstance(cur, TransformedElem):
                    stack.append(("transformed", cur, None, None, None, depth))
                    cur = cur.child
                    continue
                if callable(getattr(cur, "evaluate_with", None)):
                    if cur_resolver is None:
                        if resolver_box[0] is None:
                            resolver_box[0] = resolver_from_document(self)
                        cur_resolver = resolver_box[0]
                    rings = cur.evaluate_with(DEFAULT_PRECISION, cur_resolver, set())
                    min_x = min_y = float("inf")
                    max_x = max_y = float("-inf")
                    found = False
                    for ring in rings:
                        for x, y in ring:
                            if x < min_x:
                                min_x = x
                            if y < min_y:
                                min_y = y
                            if x > max_x:
                                max_x = x
                            if y > max_y:
                                max_y = y
                            found = True
                    result_stack.append(None if not found else (min_x, min_y, max_x - min_x, max_y - min_y))
                    return
                if isinstance(cur, Group):
                    stack.append(["group", cur, cur_resolver, list(cur.children), 0, None, depth])
                    return
                result_stack.append(cur.bounds())
                return

        _push_node(node, resolver_box[0], 0)
        while stack:
            top = stack[-1]
            if top[0] == "ref":
                stack.pop()
                original = top[1]
                own = result_stack.pop()
                result_stack.append(None if own is None else box_in_parent(original, own))
            elif top[0] == "transformed":
                stack.pop()
                wrapper = top[1]
                own = result_stack.pop()
                result_stack.append(
                    None if own is None else aabb_through(own, wrapper.child_to_wrapper())
                )
            else:
                children = top[3]
                idx = top[4]
                if idx > 0:
                    prev_child = children[idx - 1]
                    cb = result_stack.pop()
                    if cb is not None:
                        cx, cy, cw, ch = box_in_parent(prev_child, cb)
                        acc = top[5]
                        if acc is None:
                            top[5] = (cx, cy, cx + cw, cy + ch)
                        else:
                            top[5] = (
                                min(acc[0], cx),
                                min(acc[1], cy),
                                max(acc[2], cx + cw),
                                max(acc[3], cy + ch),
                            )
                if idx < len(children):
                    top[4] = idx + 1
                    _push_node(children[idx], top[2], top[6] + 1)
                else:
                    stack.pop()
                    acc = top[5]
                    if acc is None:
                        result_stack.append(None)
                    else:
                        result_stack.append((acc[0], acc[1], acc[2] - acc[0], acc[3] - acc[1]))
        return result_stack.pop() if result_stack else None

    def bounds(self) -> tuple[float, float, float, float]:
        """Return the resolved bounding box of all layers combined, skipping
        layers and containers that occupy nothing.

        Unions ``_resolved_bounds`` over ``self.layers`` (mirroring Rust's
        ``Document::bounds`` and Swift's ``Document.bounds``): resolver-backed
        live elements (such as symbol instances) are measured by evaluating
        against a lazily-built document resolver, ``Group``/``Layer`` nodes
        union their occupied children where each is drawn, through its own
        transform (returning ``None`` when empty), and any other element answers
        with its own ``bounds()``. Returns ``(0, 0, 0, 0)`` when every layer is
        ``None``.

        Readers: Fit in Window (``zoom_fit_elements`` in
        ``workspace_interpreter/view_law.py``) and the SVG writer's root
        ``viewBox`` (``document_to_svg`` in ``jas/geometry/svg.py``).
        """
        resolver_box: list = [None]
        acc: tuple[float, float, float, float] | None = None
        for layer in self.layers:
            lb = self._resolved_bounds(layer, resolver_box)
            if lb is None:
                continue
            lx, ly, lw, lh = box_in_parent(layer, lb)
            if acc is None:
                acc = (lx, ly, lx + lw, ly + lh)
            else:
                acc = (
                    min(acc[0], lx),
                    min(acc[1], ly),
                    max(acc[2], lx + lw),
                    max(acc[3], ly + lh),
                )
        if acc is None:
            return (0, 0, 0, 0)
        return (acc[0], acc[1], acc[2] - acc[0], acc[3] - acc[1])

    def get_element(self, path: ElementPath) -> Element:
        """Return the element at the given path."""
        if not path:
            raise ValueError("Path must be non-empty")
        if path[0] < 0 or path[0] >= len(self.layers):
            raise ValueError(f"Layer index {path[0]} out of range (have {len(self.layers)} layers)")
        from geometry.element import TransformedElem
        node: Element = self.layers[path[0]]
        for idx in path[1:]:
            if isinstance(node, TransformedElem):
                if idx != 0:
                    raise ValueError(f"Child index {idx} out of range for TransformedElem in path {path}")
                node = node.child
                continue
            if not isinstance(node, Group):
                raise ValueError(f"Expected Group at path, got {type(node).__name__}")
            if idx < 0 or idx >= len(node.children):
                raise ValueError(f"Child index {idx} out of range in path {path}")
            node = node.children[idx]
        return node

    def get_element_opt(self, path: ElementPath) -> "Element | None":
        """Total variant of ``get_element``: return ``None`` instead of raising
        when ``path`` is empty, out of range, or descends into a non-Group.

        Use this at sites that resolve a *possibly stale* path — e.g. a path
        held in the selection after another action deleted or moved the target.
        Mirrors Rust's ``Option``-returning ``get_element`` and OCaml's
        ``get_element_opt`` so all apps degrade gracefully rather than trapping.
        """
        try:
            return self.get_element(path)
        except ValueError:
            return None

    def toggling_element_lock(self, path: ElementPath) -> "Document":
        """Return a document with the element at ``path``'s OWN lock flag
        flipped (the Layers-panel lock toggle). Nothing is written onto its
        descendants: they are locked by inheritance (``effective_locked``),
        the materialization having been repealed (LAYER_STRUCTURE.md section
        13). Locking removes the element and its descendants from the
        selection; unlocking restores nothing. A path naming no element
        returns the document unchanged. Mirrors the Rust
        ``Document::toggling_element_lock``."""
        from dataclasses import replace as _replace
        try:
            elem = self.get_element(path)
        except (IndexError, KeyError, TypeError, AttributeError, ValueError):
            return self
        was_unlocked = not elem.locked
        new_doc = self.replace_element(path, _replace(elem, locked=was_unlocked))
        if was_unlocked:
            n = len(path)
            new_doc = _replace(new_doc, selection=frozenset(
                es for es in new_doc.selection if tuple(es.path[:n]) != tuple(path)))
        return new_doc

    def cycling_element_visibility(self, path: ElementPath) -> "Document":
        """Return a document with the element at ``path``'s OWN visibility
        advanced one step of the Layers eye cycle, preview -> outline ->
        invisible -> preview (STATUS-jas item 38), through
        ``setting_element_visibility``. A path naming no element returns the
        document unchanged. Mirrors the Rust ``Document::cycling_element_visibility``
        and the Swift ``cyclingElementVisibility(at:)``."""
        from geometry.element import Visibility
        try:
            elem = self.get_element(path)
        except (IndexError, KeyError, TypeError, AttributeError, ValueError):
            return self
        nxt = {Visibility.PREVIEW: Visibility.OUTLINE, Visibility.OUTLINE: Visibility.INVISIBLE,
               Visibility.INVISIBLE: Visibility.PREVIEW}[elem.visibility]
        return self.setting_element_visibility(path, nxt)

    def setting_element_visibility(self, path: ElementPath, visibility) -> "Document":
        """Return a document with the element at ``path``'s OWN visibility set
        to ``visibility`` (the Layers solo, STATUS-jas item 8). Nothing is
        written onto its descendants. An element that becomes invisible leaves
        the selection with its descendants, as the eye cycle's does. A path
        naming no element returns the document unchanged. Mirrors the Rust
        ``Document::setting_element_visibility`` and the Swift
        ``settingElementVisibility(at:_:)``."""
        from dataclasses import replace as _replace
        from geometry.element import Visibility
        try:
            elem = self.get_element(path)
        except (IndexError, KeyError, TypeError, AttributeError, ValueError):
            return self
        new_doc = self.replace_element(path, _replace(elem, visibility=visibility))
        if visibility == Visibility.INVISIBLE:
            n = len(path)
            new_doc = _replace(new_doc, selection=frozenset(
                es for es in new_doc.selection if tuple(es.path[:n]) != tuple(path)))
        return new_doc

    def naming_element(self, path: ElementPath, name: str) -> "Document":
        """Return a document with the element at ``path`` named ``name`` (the
        Layers rename commit, STATUS-jas item 38); an empty name clears it, so
        the row shows its type label. A path naming no element returns the
        document unchanged. Mirrors the Rust ``Document::naming_element`` and
        the Swift ``namingElement(at:_:)``."""
        from dataclasses import replace as _replace
        try:
            elem = self.get_element(path)
        except (IndexError, KeyError, TypeError, AttributeError, ValueError):
            return self
        return self.replace_element(path, _replace(elem, name=name or None))

    def active_layer_locked(self) -> bool:
        """True when the ACTIVE layer is locked, the lock read down the path.
        A document with NO layers is not locked: paste's own empty-document
        no-op is a different refusal. The out-of-range clamp mirrors the
        paste target's. Mirrors the Rust ``Document::active_layer_locked``."""
        if not self.layers:
            return False
        return self.effective_locked(
            (min(self.selected_layer, len(self.layers) - 1),))

    def effective_locked(self, path: ElementPath) -> bool:
        """True when the element at ``path`` or any ancestor is locked.

        ``locked`` is ORed down the path, as ``effective_visibility`` folds
        visibility: a child cannot be unlocked inside a locked parent
        (LAYER_STRUCTURE.md section 13). An empty path or a missing layer is
        not locked; an out-of-range child index keeps what the walk already
        saw. Mirrors the Rust ``Document::effective_locked``.
        """
        if not path or path[0] >= len(self.layers):
            return False
        from geometry.element import TransformedElem
        node: Element = self.layers[path[0]]
        locked = node.locked
        for idx in path[1:]:
            if isinstance(node, TransformedElem):
                if idx != 0:
                    return locked
                node = node.child
                locked = locked or node.locked
                continue
            if not isinstance(node, Group) or idx >= len(node.children):
                return locked
            node = node.children[idx]
            locked = locked or node.locked
        return locked

    def effective_visibility(self, path: ElementPath) -> "Visibility":
        """Return the effective visibility of the element at ``path``.

        Computed as the minimum of the visibilities of every element
        along the path from the root layer down to the target. A
        parent Group or Layer caps the visibility of everything it
        contains: if any ancestor is INVISIBLE, the result is
        INVISIBLE regardless of the target's own flag.
        """
        from geometry.element import TransformedElem, Visibility
        if not path:
            return Visibility.PREVIEW
        if path[0] >= len(self.layers):
            return Visibility.PREVIEW
        node: Element = self.layers[path[0]]
        effective = node.visibility
        for idx in path[1:]:
            if isinstance(node, TransformedElem):
                if idx != 0:
                    return effective
                node = node.child
                if node.visibility.value < effective.value:
                    effective = node.visibility
                continue
            if not isinstance(node, Group):
                return effective
            if idx >= len(node.children):
                return effective
            node = node.children[idx]
            if node.visibility.value < effective.value:
                effective = node.visibility
        return effective

    def replace_element(self, path: ElementPath, new_elem: Element) -> "Document":
        """Return a new Document with the element at path replaced by new_elem."""
        if not path:
            raise ValueError("Path must be non-empty")
        new_layers = list(self.layers)
        if len(path) == 1:
            # Only layers stand among the layers: what is none gets a nameless
            # one around it, as in a saved file.
            if not isinstance(new_elem, Layer):
                new_elem = Layer(name=None, children=(new_elem,))
            new_layers[path[0]] = new_elem
        else:
            new_layers[path[0]] = _replace_in_group(self.layers[path[0]], path[1:], new_elem)
        return dataclasses.replace(self, layers=tuple(new_layers))

    def replace_elements(self, updates: list[tuple[ElementPath, Element]]) -> "Document":
        """Return a new Document with all (path, elem) updates applied in one
        pass, rebuilding each touched container's children tuple at most once."""
        if not updates:
            return self
        new_layers = list(self.layers)
        by_layer: dict[int, list[tuple[ElementPath, Element]]] = {}
        for path, new_elem in updates:
            if not path:
                raise ValueError("Path must be non-empty")
            li = path[0]
            if len(path) == 1:
                if not isinstance(new_elem, Layer):
                    raise ValueError("Top-level element must be a Layer")
                new_layers[li] = new_elem
                by_layer.pop(li, None)
            else:
                by_layer.setdefault(li, []).append((path[1:], new_elem))
        for li, layer_updates in by_layer.items():
            new_layers[li] = _replace_many_in_group(new_layers[li], layer_updates)
        return dataclasses.replace(self, layers=tuple(new_layers))


    def insert_element_after(self, path: ElementPath, new_elem: Element) -> "Document":
        """Return a new Document with new_elem inserted immediately after path."""
        if not path:
            raise ValueError("Path must be non-empty")
        if len(path) == 1:
            new_layers = list(self.layers)
            if not isinstance(new_elem, Layer):
                raise ValueError("Top-level element must be a Layer")
            new_layers.insert(path[0] + 1, new_elem)
            return dataclasses.replace(self, layers=tuple(new_layers))
        new_layers = list(self.layers)
        new_layers[path[0]] = _insert_after_in_group(
            self.layers[path[0]], path[1:], new_elem)
        return dataclasses.replace(self, layers=tuple(new_layers))


    def deletion_target(self, path: ElementPath) -> ElementPath:
        """What deleting ``path`` removes: the path itself, except that a
        Transformed wrapper never loses its child, so deleting a wrapped child
        (``(..., w, 0)``) deletes the wrapper, at every depth of nesting.
        Mirrors Rust ``Document::deletion_target`` and Swift ``deletionTarget``."""
        from geometry.element import TransformedElem
        p = tuple(path)
        while len(p) > 2:
            parent = p[:-1]
            if isinstance(self.get_element_opt(parent), TransformedElem):
                p = parent
            else:
                break
        return p

    def delete_element(self, path: ElementPath) -> "Document":
        """Return a new Document with the element at path removed."""
        if not path:
            raise ValueError("Path must be non-empty")
        path = self.deletion_target(path)
        new_layers = list(self.layers)
        if len(path) == 1:
            del new_layers[path[0]]
        else:
            new_layers[path[0]] = _remove_from_group(self.layers[path[0]], path[1:])
        return dataclasses.replace(self, layers=tuple(new_layers))

    def delete_selection(self) -> "Document":
        """Return a new Document with all selected elements removed and selection cleared."""
        doc = self
        # Keep only paths that resolve, mapped through deletion_target, sorted in reverse
        # so deletions don't shift earlier paths.
        paths = sorted(
            {doc.deletion_target(es.path) for es in self.selection if doc.get_element_opt(es.path) is not None},
            reverse=True,
        )
        active_layer = self.selected_layer
        for path in paths:
            if doc.get_element_opt(path) is not None:
                doc = doc.delete_element(path)
                if len(path) == 1 and path[0] < active_layer:
                    active_layer -= 1
        new_layer = 0 if not doc.layers else min(max(0, active_layer), len(doc.layers) - 1)
        return dataclasses.replace(doc, selection=frozenset(), selected_layer=new_layer)


def _expect_group(node: Element, context: str) -> Group:
    """Validate that node is a Group, raising ValueError if not."""
    if not isinstance(node, Group):
        raise ValueError(f"Expected Group {context}, got {type(node).__name__}")
    return node


def _remove_from_group(node: _G, rest: ElementPath) -> _G:
    """Remove the element at rest within a container. A TransformedElem never
    loses its direct child (no-op at len(rest) == 1), but deeper paths descend
    through slot 0 into any Group it wraps. Mirrors Rust and Swift."""
    from geometry.element import TransformedElem
    if isinstance(node, TransformedElem):
        if len(rest) == 1 or rest[0] != 0:
            return node
        return dataclasses.replace(node, child=_remove_from_group(node.child, rest[1:]))
    new_children = list(node.children)
    if len(rest) == 1:
        del new_children[rest[0]]
    else:
        child = node.children[rest[0]]
        if not isinstance(child, (Group, TransformedElem)):
            _expect_group(child, "in path")
        new_children[rest[0]] = _remove_from_group(child, rest[1:])
    return dataclasses.replace(node, children=tuple(new_children))


def _insert_after_in_group(node: _G, rest: ElementPath, new_elem: Element) -> _G:
    """Insert new_elem after the position indicated by rest within a container.
    A TransformedElem never gains a second direct child (no-op at len(rest) == 1),
    but deeper paths descend through slot 0 into any Group it wraps."""
    from geometry.element import TransformedElem
    if isinstance(node, TransformedElem):
        if len(rest) == 1 or rest[0] != 0:
            return node
        return dataclasses.replace(node, child=_insert_after_in_group(node.child, rest[1:], new_elem))
    new_children = list(node.children)
    if len(rest) == 1:
        new_children.insert(rest[0] + 1, new_elem)
    else:
        child = node.children[rest[0]]
        if not isinstance(child, (Group, TransformedElem)):
            _expect_group(child, "in path")
        new_children[rest[0]] = _insert_after_in_group(child, rest[1:], new_elem)
    return dataclasses.replace(node, children=tuple(new_children))


def _replace_in_group(node: _G, rest: ElementPath, new_elem: Element) -> _G:
    """Recursively replace the element at rest within a container (Group, Layer,
    or TransformedElem at slot 0), returning the same container subtype."""
    from geometry.element import TransformedElem
    if isinstance(node, TransformedElem):
        if rest[0] != 0:
            raise ValueError(f"Child index {rest[0]} out of range for TransformedElem")
        if len(rest) == 1:
            return dataclasses.replace(node, child=new_elem)
        return dataclasses.replace(node, child=_replace_in_group(node.child, rest[1:], new_elem))
    new_children = list(node.children)
    if len(rest) == 1:
        new_children[rest[0]] = new_elem
    else:
        child = node.children[rest[0]]
        if not isinstance(child, (Group, TransformedElem)):
            _expect_group(child, "in path")
        new_children[rest[0]] = _replace_in_group(child, rest[1:], new_elem)
    return dataclasses.replace(node, children=tuple(new_children))


def _replace_many_in_group(node: _G, updates: list[tuple[ElementPath, Element]]) -> _G:
    """Recursively apply many (rest, new_elem) updates within a container,
    rebuilding each touched container's children tuple at most once."""
    from geometry.element import TransformedElem
    if isinstance(node, TransformedElem):
        child = node.child
        deeper_sub: list[tuple[ElementPath, Element]] = []
        for rest, new_elem in updates:
            if rest[0] != 0:
                raise ValueError(f"Child index {rest[0]} out of range for TransformedElem")
            if len(rest) == 1:
                child = new_elem
                deeper_sub.clear()
            else:
                deeper_sub.append((rest[1:], new_elem))
        if deeper_sub:
            child = _replace_many_in_group(child, deeper_sub)
        return dataclasses.replace(node, child=child)
    new_children = list(node.children)
    deeper: dict[int, list[tuple[ElementPath, Element]]] = {}
    for rest, new_elem in updates:
        idx = rest[0]
        if len(rest) == 1:
            new_children[idx] = new_elem
            deeper.pop(idx, None)
        else:
            deeper.setdefault(idx, []).append((rest[1:], new_elem))
    for idx, sub in deeper.items():
        child = new_children[idx]
        if not isinstance(child, (Group, TransformedElem)):
            _expect_group(child, "in path")
        new_children[idx] = _replace_many_in_group(child, sub)
    return dataclasses.replace(node, children=tuple(new_children))
