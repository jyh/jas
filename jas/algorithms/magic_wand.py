"""Magic Wand match predicate.

Pure function: given a seed element, a candidate element, and the
nine ``state.magic_wand_*`` configuration values, decide whether
the candidate is "similar" to the seed under the enabled criteria.

See ``transcripts/MAGIC_WAND_TOOL.md`` §Predicate for the rules.
Cross-language parity is mechanical with the Rust / Swift / OCaml
ports.
"""

from __future__ import annotations

import math
from dataclasses import dataclass

from geometry.element import (
    BlendMode, Element, Fill, Group, Layer, Stroke, TransformedElem, Visibility,
)


@dataclass(frozen=True)
class MagicWandConfig:
    """The five-criterion configuration mirrors ``state.magic_wand_*``.

    Each criterion has an enabled flag (true = participate in the
    predicate) and, where applicable, a tolerance.
    """

    fill_color: bool = True
    fill_tolerance: float = 32.0  # Euclidean RGB distance, 0..255 scale.

    stroke_color: bool = True
    stroke_tolerance: float = 32.0

    stroke_weight: bool = True
    stroke_weight_tolerance: float = 5.0  # |delta width| in pt.

    opacity: bool = True
    opacity_tolerance: float = 5.0  # |delta opacity| * 100 in pp.

    blending_mode: bool = False  # exact-match — no tolerance.


def _fill_of(e: Element) -> Fill | None:
    return getattr(e, "fill", None)


def _stroke_of(e: Element) -> Stroke | None:
    return getattr(e, "stroke", None)


def _opacity_of(e: Element) -> float:
    return getattr(e, "opacity", 1.0)


def _blend_mode_of(e: Element) -> BlendMode:
    return getattr(e, "blend_mode", BlendMode.NORMAL)


def _rgb_distance(a: tuple[float, float, float, float],
                  b: tuple[float, float, float, float]) -> float:
    """Euclidean RGB distance on the 0..255 scale.

    Inputs are ``Color.to_rgba()`` outputs (R, G, B, A) in
    ``[0.0, 1.0]``; we scale R, G, B to ``[0, 255]`` and ignore
    alpha (``Fill`` / ``Stroke`` carry their own ``opacity`` field).
    """
    dr = (a[0] - b[0]) * 255.0
    dg = (a[1] - b[1]) * 255.0
    db = (a[2] - b[2]) * 255.0
    return math.sqrt(dr * dr + dg * dg + db * db)


def _fill_color_matches(seed: Fill | None, cand: Fill | None,
                        tolerance: float) -> bool:
    if seed is None and cand is None:
        return True
    if seed is None or cand is None:
        return False
    return _rgb_distance(seed.color.to_rgba(), cand.color.to_rgba()) <= tolerance


def _stroke_color_matches(seed: Stroke | None, cand: Stroke | None,
                          tolerance: float) -> bool:
    if seed is None and cand is None:
        return True
    if seed is None or cand is None:
        return False
    return _rgb_distance(seed.color.to_rgba(), cand.color.to_rgba()) <= tolerance


def _stroke_weight_matches(seed: Stroke | None, cand: Stroke | None,
                            tolerance: float) -> bool:
    if seed is None and cand is None:
        return True
    if seed is None or cand is None:
        return False
    return abs(seed.width - cand.width) <= tolerance


def _opacity_matches(seed: float, cand: float, tolerance: float) -> bool:
    return abs(seed - cand) * 100.0 <= tolerance


def _blending_mode_matches(seed: BlendMode, cand: BlendMode) -> bool:
    return seed == cand


def magic_wand_match(seed: Element, candidate: Element,
                     cfg: MagicWandConfig) -> bool:
    """Return ``True`` iff the candidate is similar to the seed.

    AND across all enabled criteria — a single disqualifying
    criterion means no match. When all criteria are disabled the
    function returns ``False``; the click handler treats this case
    as "select only the seed itself", but that is the caller's
    responsibility.
    """
    any_enabled = (cfg.fill_color or cfg.stroke_color
                   or cfg.stroke_weight or cfg.opacity
                   or cfg.blending_mode)
    if not any_enabled:
        return False
    if cfg.fill_color and not _fill_color_matches(
            _fill_of(seed), _fill_of(candidate), cfg.fill_tolerance):
        return False
    if cfg.stroke_color and not _stroke_color_matches(
            _stroke_of(seed), _stroke_of(candidate), cfg.stroke_tolerance):
        return False
    if cfg.stroke_weight and not _stroke_weight_matches(
            _stroke_of(seed), _stroke_of(candidate),
            cfg.stroke_weight_tolerance):
        return False
    if cfg.opacity and not _opacity_matches(
            _opacity_of(seed), _opacity_of(candidate), cfg.opacity_tolerance):
        return False
    if cfg.blending_mode and not _blending_mode_matches(
            _blend_mode_of(seed), _blend_mode_of(candidate)):
        return False
    return True


def has_eligible_leaf(elem: Element) -> bool:
    """Whether *elem* (a leaf, group, or TransformedElem wrapper) holds at
    least one unlocked, visible leaf (row 879)."""
    if elem.locked or elem.visibility == Visibility.INVISIBLE:
        return False
    if isinstance(elem, (Group, Layer)):
        return any(has_eligible_leaf(c) for c in elem.children)
    if isinstance(elem, TransformedElem):
        return has_eligible_leaf(elem.child)
    return True


def _walk_eligible_in(elem: Element, cur_path: tuple[int, ...],
                      in_wrapper: bool, visit) -> None:
    if elem.locked or elem.visibility == Visibility.INVISIBLE:
        return
    if isinstance(elem, (Group, Layer)):
        for i, child in enumerate(elem.children):
            next_path = cur_path if in_wrapper else cur_path + (i,)
            _walk_eligible_in(child, next_path, in_wrapper, visit)
        return
    if isinstance(elem, TransformedElem):
        _walk_eligible_in(elem.child, cur_path, True, visit)
        return
    visit(cur_path, elem)


def walk_eligible(doc, visit) -> None:
    """Walk *doc* and invoke ``visit(path, leaf)`` for every eligible leaf
    element. Descends into Group/Layer (extending path) and into
    TransformedElem (keeping the wrapper's path as one unit, row 879)."""
    for li, layer in enumerate(doc.layers):
        _walk_eligible_in(layer, (li,), False, visit)


def magic_wand_select(doc, seed_path: tuple[int, ...],
                      cfg: MagicWandConfig) -> list[tuple[int, ...]]:
    """Reference implementation of ``doc.magic_wand.apply`` candidate selection.
    Mirrors Rust ``magic_wand_apply`` and Swift ``magicWandApply``."""
    try:
        seed_elem = doc.get_element(seed_path)
    except (IndexError, KeyError, TypeError):
        return []
    if seed_elem.locked or seed_elem.visibility == Visibility.INVISIBLE:
        return []
    if isinstance(seed_elem, TransformedElem) and not has_eligible_leaf(seed_elem):
        return []
    # Unwrap nested TransformedElem on the seed for attribute comparison
    # (Rust/Swift delegate fill/stroke on TransformedElem to its child).
    cmp_seed = seed_elem
    while isinstance(cmp_seed, TransformedElem):
        cmp_seed = cmp_seed.child

    matches: list[tuple[int, ...]] = []

    def _visit(path: tuple[int, ...], candidate: Element) -> None:
        if path == seed_path or magic_wand_match(cmp_seed, candidate, cfg):
            if not matches or matches[-1] != path:
                matches.append(path)

    walk_eligible(doc, _visit)
    return matches
