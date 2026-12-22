"""Opacity panel preview resolution law (Item 33, row 664; OPACITY.md §States / §Multi-selection).

Mirrors Rust `element_preview::resolve_opacity_preview` and Swift `resolveOpacityPreview`.
"""

from __future__ import annotations


def resolve_opacity_preview(doc, selection: list[list[int]], key: str) -> dict:
    """Resolve what an Opacity preview tile draws for `(doc, selection, key)`.

    `key` is `"content"` or `"mask"`.
    Returns a dict with:
      - `kind`: `"empty"`, `"empty_glyph"`, `"element"`, or `"mask"`
      - `element_path`: document-order path `list[int]` or `None`
      - `ground`: `"white"` or `"black"`
      - `dimmed`: `bool` (`True` iff `mask.disabled`)
    """
    valid: list[list[int]] = []
    seen: set[tuple[int, ...]] = set()
    for p in sorted((list(path) for path in selection), key=tuple):
        tp = tuple(p)
        if tp in seen:
            continue
        if doc.get_element(tp) is not None:
            seen.add(tp)
            valid.append(p)

    if key == "content":
        if not valid:
            return {"kind": "empty", "element_path": None, "ground": "white", "dimmed": False}
        return {"kind": "element", "element_path": valid[0], "ground": "white", "dimmed": False}

    if key == "mask":
        if not valid:
            return {"kind": "empty_glyph", "element_path": None, "ground": "white", "dimmed": False}
        masks = []
        for p in valid:
            elem = doc.get_element(tuple(p))
            m = getattr(elem, "mask", None) if elem is not None else None
            if m is None:
                return {"kind": "empty_glyph", "element_path": None, "ground": "white", "dimmed": False}
            masks.append(m)
        first = masks[0]
        if not all(m == first for m in masks[1:]):
            return {"kind": "empty_glyph", "element_path": None, "ground": "white", "dimmed": False}
        return {
            "kind": "mask",
            "element_path": valid[0],
            "ground": "black" if first.clip else "white",
            "dimmed": bool(first.disabled),
        }

    return {"kind": "empty", "element_path": None, "ground": "white", "dimmed": False}
