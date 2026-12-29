"""Document-aware evaluator primitives.

``hit_test`` / ``hit_test_deep`` / ``selection_contains`` /
``selection_empty`` need access to the current Document while
expressions are being evaluated. ``YamlTool``'s dispatch handler
calls :func:`register_document` before running a handler's effects;
the returned guard's ``restore`` method reinstates the prior
document (typically at the end of the dispatch block).

Returns plain Python types (``list | None`` for paths, ``bool``
for selection checks) so ``expr_eval`` can wrap them as
:class:`Value`\\s without importing this module at the top. GTK/
Qt apps run single-threaded, so the module-local ``_current``
ref plays the role of Rust's thread-local.
"""

from __future__ import annotations

from typing import Callable


# Module-local slot for the current Document. None means no document
# is registered; hit_test and friends return their "miss" values.
_current = None
# The zoom of the view it is seen in: how near a click must be is a distance on
# the screen (`hit_law.tolerance`).
_current_zoom = 1.0


class DocGuard:
    """Registration handle returned by :func:`register_document`.

    Call ``guard.restore()`` to reinstate the prior document slot.
    Nested registrations stack via the captured ``_prior``.
    """

    def __init__(self, prior, prior_zoom=1.0):
        self._prior = prior
        self._prior_zoom = prior_zoom

    def restore(self) -> None:
        global _current, _current_zoom
        _current, _current_zoom = self._prior, self._prior_zoom


def register_document(doc, zoom: float = 1.0) -> DocGuard:
    """Register ``doc`` as the current document for doc-aware
    primitives. Returns a guard; call ``guard.restore()`` to put
    back the prior document (which may be ``None``)."""
    global _current, _current_zoom
    guard = DocGuard(_current, _current_zoom)
    _current, _current_zoom = doc, zoom if zoom > 0 else 1.0
    return guard


def current_zoom() -> float:
    return _current_zoom


class with_doc:
    """Context-manager equivalent of register_document + restore."""

    def __init__(self, doc, zoom: float = 1.0):
        self._doc = doc
        self._zoom = zoom
        self._guard: DocGuard | None = None

    def __enter__(self):
        self._guard = register_document(self._doc, self._zoom)
        return self

    def __exit__(self, exc_type, exc_val, exc_tb):
        if self._guard is not None:
            self._guard.restore()
        return False


def hit_test(x: float, y: float, root=None):
    """Top-level layer-child scan. Returns ``[li, ci]`` of the topmost
    child whose PAINTED geometry is under the point, or ``None`` on
    miss / no registered doc. The law is ``hit_law`` (SELECTION_TOOL.md
    § Hit test: painted geometry); a group is hit when any child is.

    With ``root`` (a non-empty index path: the innermost isolation entry,
    G11), the same scan over the children of the container AT ``root``,
    returning ``root + [i]``; the descent composes each ancestor's visibility
    cap and transform as the layer step does. ``None`` outside the root, on a
    non-container root, or on a root that does not resolve."""
    from geometry.live import DocResolver
    from workspace_interpreter import hit_law
    if _current is None:
        return None
    resolver = DocResolver(_current)
    if root:
        layers = _current.layers
        if not (0 <= root[0] < len(layers)):
            return None
        cur = layers[root[0]]
        vis = hit_law.blocks_hit(cur, _layer_cap())
        local = hit_law.to_local(cur, x, y) if vis is not None else None
        to_doc = getattr(cur, "transform", None)
        for idx in root[1:]:
            if local is None:
                return None
            kids = getattr(cur, "children", None)
            if not hit_law.is_container(cur) or kids is None or not (0 <= idx < len(kids)):
                return None
            cur = kids[idx]
            vis = hit_law.blocks_hit(cur, vis)
            local = hit_law.to_local(cur, local[0], local[1]) if vis is not None else None
            to_doc = hit_law._compose_to_doc(to_doc, getattr(cur, "transform", None))
        if local is None or not hit_law.is_container(cur):
            return None
        children = cur.children
        for ci in range(len(children) - 1, -1, -1):
            if hit_law.painted_hit(children[ci], local[0], local[1], vis, resolver, to_doc):
                return list(root) + [ci]
        return None
    layers = _current.layers
    for li in range(len(layers) - 1, -1, -1):
        layer = layers[li]
        vis = hit_law.blocks_hit(layer, _layer_cap())
        if vis is None:
            continue
        local = hit_law.to_local(layer, x, y)
        if local is None:
            continue
        to_doc = getattr(layer, "transform", None)
        children = getattr(layer, "children", ())
        for ci in range(len(children) - 1, -1, -1):
            if hit_law.painted_hit(children[ci], local[0], local[1], vis, resolver, to_doc):
                return [li, ci]
    return None


def hit_test_deep(x: float, y: float, *, include_locked: bool = False):
    """Recurse into groups; returns the path of the deepest painted leaf.
    With ``include_locked=True`` (Eyedropper source sampling, row 896), locked
    elements and containers remain hittable while hidden ones stay excluded."""
    from geometry.live import DocResolver
    from workspace_interpreter import hit_law
    if _current is None:
        return None
    layers = _current.layers
    resolver = DocResolver(_current)
    for li in range(len(layers) - 1, -1, -1):
        r = hit_law.deep_hit(
            layers[li], [li], x, y, _layer_cap(), resolver,
            include_locked=include_locked,
        )
        if r is not None:
            return r
    return None


def _layer_cap():
    from geometry.element import Visibility
    return Visibility.PREVIEW


def is_group(path) -> bool:
    """True when ``path`` resolves, in the current doc, to a Group (G11)."""
    from geometry.element import Group
    if _current is None or not path:
        return False
    layers = _current.layers
    if not (0 <= path[0] < len(layers)):
        return False
    cur = layers[path[0]]
    for idx in path[1:]:
        kids = getattr(cur, "children", None)
        if kids is None or not (0 <= idx < len(kids)):
            return False
        cur = kids[idx]
    # EXACT type: a Layer subclasses Group here, and a layer is not a group.
    return type(cur) is Group


def selection_contains(path) -> bool:
    """True when ``path`` is in the current doc's selection
    (regardless of kind)."""
    if _current is None:
        return False
    doc = _current
    target = tuple(path)
    for es in doc.selection:
        if es.path == target:
            return True
    return False


def selection_empty() -> bool:
    """True when the current doc's selection is empty (or no doc)."""
    if _current is None:
        return True
    return len(_current.selection) == 0
