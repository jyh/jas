"""The artwork on an artboard that Duplicate Artboards copies, and the copying
(transcripts/ARTBOARDS.md, Menu). Mirrors Rust ``document/artboard_artwork.rs``,
whose other half, the artboard tool's drags, this layer does not have.
"""

from __future__ import annotations

import dataclasses

from document.controller import _accumulated_transform, element_moved_on_page
from geometry.element import Group, Layer, aabb_through, clear_ids, translate_element


def artwork_on_artboard(doc, artboard_id: str) -> list[tuple[int, ...]]:
    """The paths of the elements whose box on the page lies wholly in the
    artboard, whatever other artboard they lie in too. A group or an inner layer
    that does is one path; else its members are asked, at every depth, unless a
    mask cuts it. In document order."""
    board = next((a for a in doc.artboards if a.id == artboard_id), None)
    if board is None:
        return []
    out: list[tuple[int, ...]] = []

    def walk(path: tuple[int, ...], elem) -> None:
        box = elem.bounds()
        t = _accumulated_transform(doc, path)
        if t is not None:
            box = aabb_through(box, t)
        x, y, w, h = box
        if (x >= board.x and y >= board.y and x + w <= board.x + board.width
                and y + h <= board.y + board.height):
            out.append(path)
            return
        mask = getattr(elem, "mask", None)
        if (mask is not None and not mask.disabled) or not isinstance(elem, (Group, Layer)):
            return
        for i, child in enumerate(elem.children):
            walk(path + (i,), child)

    for li, layer in enumerate(doc.layers):
        for ci, child in enumerate(layer.children):
            walk((li, ci), child)
    return out


def artwork_on_artboards(doc, artboard_ids) -> list[tuple[int, ...]]:
    """What lies wholly on any of the artboards, each element once: one whose
    group is taken whole is in that group and is not named beside it. In document
    order."""
    every = {p for i in artboard_ids for p in artwork_on_artboard(doc, i)}
    return sorted(p for p in every if not any(p[:n] in every for n in range(1, len(p))))


def layers_with_copies(doc, paths, dx: float, dy: float) -> tuple:
    """The layers with a copy of each element at ``paths``, moved by ``(dx, dy)``
    on the page, at the end of the top-level layer it comes from, in their order
    and without ids. A container that is not named, but holds one that is, is
    copied with those members alone."""
    wanted = {tuple(p) for p in paths}

    def copy(path: tuple[int, ...], elem):
        if path in wanted:
            return clear_ids(element_moved_on_page(doc, path, dx, dy) or translate_element(elem, dx, dy))
        if not isinstance(elem, (Group, Layer)):
            return None
        kids = tuple(c for i, k in enumerate(elem.children)
                     if (c := copy(path + (i,), k)) is not None)
        return clear_ids(dataclasses.replace(elem, children=kids)) if kids else None

    out = []
    for li, layer in enumerate(doc.layers):
        copies = tuple(c for ci, k in enumerate(layer.children)
                       if (c := copy((li, ci), k)) is not None)
        out.append(dataclasses.replace(layer, children=tuple(layer.children) + copies) if copies else layer)
    return tuple(out)
