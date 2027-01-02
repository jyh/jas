"""The artwork on an artboard that Duplicate Artboards copies, and the copying
(transcripts/ARTBOARDS.md, Menu), and the moving of artboards with their artwork
that Rearrange does. Mirrors Rust ``document/artboard_artwork.rs``; the artboard
tool's drags this layer does not have.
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
    return [path for path, _ in _carried(doc, lambda box: _holds(board, box) or None)]


def _holds(board, box) -> bool:
    x, y, w, h = box
    return (x >= board.x and y >= board.y and x + w <= board.x + board.width
            and y + h <= board.y + board.height)


def _carried(doc, takes) -> list[tuple[tuple[int, ...], object]]:
    """The paths of the elements for whose box on the page ``takes`` has an answer
    that is not None, each with it, as :func:`artwork_on_artboard` says."""
    out: list[tuple[tuple[int, ...], object]] = []

    def walk(path: tuple[int, ...], elem) -> None:
        box = elem.bounds()
        t = _accumulated_transform(doc, path)
        if t is not None:
            box = aabb_through(box, t)
        if (answer := takes(box)) is not None:
            out.append((path, answer))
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


def rearranged(artboards, layout: str, columns: int, rtl: bool, spacing: float):
    """Where the artboards come to stand when they are rearranged, each one's top
    left corner, in the order of the list (ARTBOARDS_PRINT.md, *Rearranging all
    artboards*). ``None`` for a layout that is none. Mirrors Rust ``rearranged``."""
    n, columns = max(len(artboards), 1), max(columns, 1)
    rows = (n - 1) // columns + 1
    cell = {"grid_by_row": lambda i: (i % columns, i // columns), "grid_by_column": lambda i: (i // rows, i % rows),
            "row": lambda i: (i, 0), "column": lambda i: (0, i)}.get(layout)
    if cell is None:
        return None
    cells = [cell(i) for i in range(len(artboards))]
    wide, high = [0.0] * n, [0.0] * n
    for (c, r), a in zip(cells, artboards):
        wide[c], high[r] = max(wide[c], a.width), max(high[r], a.height)
    x, y = (artboards[0].x, artboards[0].y) if artboards else (0.0, 0.0)
    return [(x + (-sum(w + spacing for w in wide[1:c + 1]) if rtl else sum(w + spacing for w in wide[:c])),
             y + sum(h + spacing for h in high[:r])) for c, r in cells]


def with_artboards_moved(doc, by: dict[str, tuple[float, float]], artwork: bool):
    """The document with each artboard moved as ``by`` says for its id, and with
    ``artwork`` the elements that lie wholly in it and in no other. Mirrors Rust
    ``with_artboards_moved``."""
    from document.together import moves_on_page, settle_copies
    layers = doc.layers
    if artwork:
        def takes(box):
            on = [a for a in doc.artboards if _holds(a, box)]
            return (by.get(on[0].id) if by.get(on[0].id) != (0.0, 0.0) else None) if len(on) == 1 else None
        far = _carried(doc, takes)
        moves, far = moves_on_page(doc, far), dict(far)

        def moved(path, elem):
            if path in far:
                dx, dy = far[path]
                return settle_copies(element_moved_on_page(doc, path, dx, dy) or translate_element(elem, dx, dy), moves)
            if not isinstance(elem, (Group, Layer)):
                return elem
            return dataclasses.replace(elem, children=tuple(moved(path + (i,), c) for i, c in enumerate(elem.children)))
        layers = tuple(moved((i,), layer) for i, layer in enumerate(doc.layers))
    return dataclasses.replace(doc, layers=layers, artboards=tuple(
        dataclasses.replace(a, x=a.x + by.get(a.id, (0.0, 0.0))[0], y=a.y + by.get(a.id, (0.0, 0.0))[1])
        for a in doc.artboards))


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
