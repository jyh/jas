"""An original and its live copies, moved together. Mirrors Rust
``document/together.rs``, whose header is the full statement (SYMBOLS.md
section 7, Move): a live copy goes along when its original moves, so one that is
moved as well gives back what the original brings it, and everything goes
exactly as far as it was asked to. The copy's transform T becomes
``c * T * d^-1``."""

from __future__ import annotations

import dataclasses


def _inside(frame, dx: float, dy: float) -> tuple[float, float]:
    """A vector of the parent's, inside ``frame``; as it is where there is no
    inverse, as the movers take it."""
    inv = frame.inverse() if frame is not None else None
    if inv is None:
        return (dx, dy)
    return (inv.a * dx + inv.c * dy, inv.b * dx + inv.d * dy)


def moves_of(moved) -> dict[str, tuple[float, float]]:
    """How far each named thing goes, as its own parent sees it, for whole
    elements each with how far it goes as its parent sees it. Empty where none of
    them is, or holds, a live copy: there is nothing to give back."""
    from document.op_apply import _parts
    from geometry.element import ReferenceElem, TransformedElem
    out: dict[str, tuple[float, float]] = {}

    def note(e, by) -> None:
        # What a live copy can name and what is moved: the element and, in a
        # container or a compound shape, what is in it. The child of a
        # transformed element stays where it is: its matrix is moved.
        if getattr(e, "id", None) is not None:
            out.setdefault(e.id, by)
        children = getattr(e, "children", None) or getattr(e, "operands", None)
        if children:
            by = _inside(e.transform, *by)
            for c in children:
                note(c, by)

    if any(isinstance(p, ReferenceElem) for e, _ in moved for p in _parts(e)):
        for e, by in moved:
            note(e, by)
    return out


def moves_on_page(doc, moved) -> dict[str, tuple[float, float]]:
    """:func:`moves_of` for the elements at paths, each with how far it goes on
    the PAGE."""
    from document.controller import _accumulated_transform, _find_element_by_id
    from document.op_apply import _parts
    from geometry.element import ReferenceElem, TransformedElem
    moved = [
        (doc.get_element(path), _inside(_accumulated_transform(doc, path, include_own=False), *by))
        for path, by in moved]
    out = moves_of(moved)

    def follow(name: str, seen: set[str]):
        # How far `name` goes. A copy that is not moved itself goes along with
        # its original, so a copy of that one has that to give back.
        if name in out:
            return out[name]
        if name in seen:
            return None
        seen.add(name)
        copy = _find_element_by_id(doc, name)
        wrappers = []
        while isinstance(copy, TransformedElem):
            # A scaled copy wears its name on the wrapper; the copy is inside.
            wrappers.append(copy)
            copy = copy.child
        by = follow(copy.target, seen) if isinstance(copy, ReferenceElem) else None
        if by is not None:
            by = _brings(copy, *by)
            for w in reversed(wrappers):
                m = w.matrix
                by = (m.a * by[0] + m.c * by[1], m.b * by[0] + m.d * by[1])
                own = w.transform
                if own is not None:
                    by = (own.a * by[0] + own.c * by[1], own.b * by[0] + own.d * by[1])
            out[name] = by
        return out.get(name)

    if out:
        for e, _ in moved:
            for p in _parts(e):
                if isinstance(p, ReferenceElem):
                    follow(p.target, set())
    return out


def _brings(copy, dx: float, dy: float) -> tuple[float, float]:
    """How far a copy goes when its original goes by (dx, dy): as its own
    transform, and the instance's, turn that."""
    from geometry.element import Transform
    full = copy.transform or Transform()
    if copy.instance_transform is not None:
        full = full.multiply(copy.instance_transform)
    return (full.a * dx + full.c * dy, full.b * dx + full.d * dy)


def settle_copies(elem, moves: dict[str, tuple[float, float]]):
    """``elem``, already moved, with every live copy it is or holds giving back
    what its original brings it."""
    from geometry.element import ReferenceElem, TransformedElem, Transform
    if not moves:
        return elem
    if isinstance(elem, ReferenceElem):
        if elem.target not in moves:
            return elem
        dx, dy = _brings(elem, *moves[elem.target])
        own = elem.transform or Transform()
        back = dataclasses.replace(own, e=own.e - dx, f=own.f - dy)
        return dataclasses.replace(elem, transform=None if back == Transform() else back)
    change = {}
    for field in ("children", "operands"):
        if getattr(elem, field, None):
            change[field] = tuple(settle_copies(c, moves) for c in getattr(elem, field))
    if getattr(elem, "child", None) is not None:
        change["child"] = settle_copies(elem.child, moves)
    return dataclasses.replace(elem, **change) if change else elem
