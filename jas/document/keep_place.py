"""Preserve on-page geometry across reparenting operations
(transcripts/EDIT_SEMANTICS_FREEZE.md section 3.4, COMPOSE).

When an element moves from ancestor transform chain ``old_anc`` to ``new_anc``,
its own transform is premultiplied by ``M = F_new^-1 * F_old`` (after canceling
any shared leading ancestors so ungrouping under a singular outer container
still composes without inverting the outer frame). If the remaining ``F_new``
is singular (non-invertible, ``|det| < 1e-12``), the element's transform is
left unchanged rather than manufacturing an infinite matrix. An element with an
unlinked mask (``mask.linked == False``) updates ``mask.unlink_transform`` by
the same ``M``.

Live copies (``ReferenceElem``) draw their target with the target's own
transform under ``instance_transform``; whenever an element with an ``id`` has
its own transform premultiplied by ``M_target`` (and a copy's own frame changes
by ``M_copy``), the copy's transform becomes
``M_copy * T * I * M_target^-1 * I^-1``.

Mirrors Rust ``document::keep_place`` and Swift ``KeepPlace``.
"""
from __future__ import annotations

import dataclasses
import math

from geometry.element import Group, Layer, ReferenceElem, Transform

ElementPath = tuple[int, ...]


def _near(a: Transform, b: Transform) -> bool:
    return all(
        abs(x - y) <= 1e-9 * max(1.0, abs(x), abs(y))
        for x, y in zip((a.a, a.b, a.c, a.d, a.e, a.f), (b.a, b.b, b.c, b.d, b.e, b.f))
    )


def _is_finite(t: Transform) -> bool:
    return all(math.isfinite(v) for v in (t.a, t.b, t.c, t.d, t.e, t.f))


def ancestor_transforms(doc, path: ElementPath) -> list[Transform]:
    """Non-None transforms of all proper ancestors of ``path`` in ``doc``,
    including each enclosing ``TransformedElem``'s ``matrix``."""
    from geometry.element import TransformedElem
    out: list[Transform] = []
    for depth in range(1, len(path)):
        anc = doc.get_element_opt(path[:depth])
        if anc is None:
            break
        tf = getattr(anc, "transform", None)
        if tf is not None:
            out.append(tf)
        if isinstance(anc, TransformedElem):
            out.append(anc.matrix)
    return out


def _product(ts: list[Transform]) -> Transform:
    acc = Transform()
    for t in ts:
        acc = acc.multiply(t)
    return acc


def _relative_transform(
    old_anc: list[Transform], new_anc: list[Transform]
) -> Transform | None:
    """Return ``F_new^-1 * F_old`` with shared leading ancestors canceled,
    or ``None`` when the net change is identity or ``F_new`` is singular."""
    k = 0
    limit = min(len(old_anc), len(new_anc))
    while k < limit and _near(old_anc[k], new_anc[k]):
        k += 1
    b = _product(old_anc[k:])
    c = _product(new_anc[k:])
    ident = Transform()
    if _near(c, ident):
        m = b
    else:
        c_inv = c.inverse()
        if c_inv is None:
            return None
        m = c_inv.multiply(b)
    if not _is_finite(m) or _near(m, ident):
        return None
    return m


def _apply_frame_change(elem, m: Transform):
    """Premultiply ``elem.transform`` (and an unlinked mask's
    ``unlink_transform``) by ``m``, clearing near-identity back to ``None``."""
    ident = Transform()
    t_old = getattr(elem, "transform", None) or ident
    t_new = m.multiply(t_old)
    changes: dict = {"transform": None if _near(t_new, ident) else t_new}
    mask = getattr(elem, "mask", None)
    if mask is not None and not mask.linked:
        u_old = mask.unlink_transform or ident
        u_new = m.multiply(u_old)
        changes["mask"] = dataclasses.replace(
            mask, unlink_transform=None if _near(u_new, ident) else u_new
        )
    return dataclasses.replace(elem, **changes)


def _compensate_references(elem, named: dict[str, Transform]):
    """Pass 2: adjust every ``ReferenceElem`` whose target is in ``named``."""
    ident = Transform()
    changes: dict = {}
    mask_delta: Transform | None = None
    if isinstance(elem, ReferenceElem):
        m_target = named.get(elem.target)
        if m_target is not None:
            back = m_target.inverse()
            if back is not None:
                t_cur = elem.transform or ident
                inst = elem.instance_transform
                if inst is None:
                    t_new = t_cur.multiply(back)
                    if _is_finite(t_new):
                        changes["transform"] = None if _near(t_new, ident) else t_new
                        mask_delta = m_target
                else:
                    away = inst.inverse()
                    if away is not None:
                        t_new = t_cur.multiply(inst).multiply(back).multiply(away)
                        if _is_finite(t_new):
                            changes["transform"] = None if _near(t_new, ident) else t_new
                            dm = inst.multiply(m_target).multiply(away)
                            if _is_finite(dm) and not _near(dm, ident):
                                mask_delta = dm
    for field in ("children", "operands"):
        kids = getattr(elem, field, None)
        if kids:
            new_kids = tuple(_compensate_references(c, named) for c in kids)
            if any(a is not b for a, b in zip(new_kids, kids)):
                changes[field] = new_kids
    child = getattr(elem, "child", None)
    if child is not None:
        new_child = _compensate_references(child, named)
        if new_child is not child:
            changes["child"] = new_child
    mask = getattr(elem, "mask", None)
    if mask is not None and mask.subtree is not None:
        new_sub = _compensate_references(mask.subtree, named)
        if mask.linked and mask_delta is not None:
            new_sub = _apply_frame_change(new_sub, mask_delta)
        if new_sub is not mask.subtree:
            changes["mask"] = dataclasses.replace(mask, subtree=new_sub)
    return dataclasses.replace(elem, **changes) if changes else elem


def keep_place(doc, moved: dict[ElementPath, list[Transform]]):
    """Compose ancestor frame changes for each moved path in ``doc`` and
    compensate live copies (``ReferenceElem``) referencing changed originals."""
    if not moved:
        return doc

    ancestor_prefixes: set[ElementPath] = set()
    for p in moved:
        for depth in range(1, len(p)):
            ancestor_prefixes.add(p[:depth])

    named: dict[str, Transform] = {}

    def walk(elem, path: ElementPath, new_anc: list[Transform]):
        own_tf = getattr(elem, "transform", None)
        old_anc = moved.get(path)
        updated = elem
        if old_anc is not None:
            m = _relative_transform(old_anc, new_anc)
            if m is not None:
                updated = _apply_frame_change(elem, m)
                eid = getattr(elem, "id", None)
                if eid is not None:
                    named.setdefault(eid, m)
                child_anc = old_anc + ([own_tf] if own_tf is not None else [])
            else:
                child_anc = new_anc + ([own_tf] if own_tf is not None else [])
        else:
            child_anc = new_anc + ([own_tf] if own_tf is not None else [])

        if path in ancestor_prefixes:
            from geometry.element import TransformedElem
            if isinstance(updated, (Group, Layer)):
                kids = updated.children
                new_kids = tuple(
                    walk(c, path + (i,), child_anc) for i, c in enumerate(kids)
                )
                if any(a is not b for a, b in zip(new_kids, kids)):
                    updated = dataclasses.replace(updated, children=new_kids)
            elif isinstance(updated, TransformedElem):
                new_child = walk(updated.child, path + (0,), child_anc + [updated.matrix])
                if new_child is not updated.child:
                    updated = dataclasses.replace(updated, child=new_child)
        return updated

    new_layers = tuple(
        walk(layer, (i,), []) for i, layer in enumerate(doc.layers)
    )
    new_symbols = doc.symbols
    if named:
        new_layers = tuple(_compensate_references(layer, named) for layer in new_layers)
        if doc.symbols:
            new_symbols = tuple(_compensate_references(sym, named) for sym in doc.symbols)
    layers_same = all(a is b for a, b in zip(new_layers, doc.layers))
    symbols_same = all(a is b for a, b in zip(new_symbols, doc.symbols))
    if layers_same and symbols_same:
        return doc
    return dataclasses.replace(doc, layers=new_layers, symbols=new_symbols)


def keep_place_from_moves(
    old_doc, new_doc, moves: list[tuple[ElementPath, ElementPath]]
):
    """Apply ``keep_place`` given ``(old_path, new_path)`` pairs."""
    moved = {
        new_p: ancestor_transforms(old_doc, old_p)
        for old_p, new_p in moves
    }
    return keep_place(new_doc, moved)


@dataclasses.dataclass(frozen=True)
class AncestorStep:
    """One ancestor frame step, tracking whether it scales stroke widths."""
    transform: Transform
    scale_strokes: bool = True


def ancestor_steps(doc, path: ElementPath) -> list[AncestorStep]:
    """Ordered ancestor frame steps (outer -> inner) of ``path`` in ``doc``."""
    from geometry.element import TransformedElem
    out: list[AncestorStep] = []
    for depth in range(1, len(path)):
        anc = doc.get_element_opt(path[:depth])
        if anc is None:
            break
        tf = getattr(anc, "transform", None)
        if tf is not None:
            out.append(AncestorStep(tf, True))
        if isinstance(anc, TransformedElem):
            out.append(AncestorStep(anc.matrix, anc.scale_strokes))
    return out


def _safe_uniform_scale(t: Transform) -> float:
    """``sqrt(|det(t)|)`` scaled by max linear entry to avoid overflow/underflow."""
    s = max(abs(t.a), abs(t.b), abs(t.c), abs(t.d))
    if s == 0.0:
        return 0.0
    if not math.isfinite(s):
        return math.inf
    a, b, c, d = t.a / s, t.b / s, t.c / s, t.d / s
    return s * math.sqrt(abs(a * d - b * c))


def _stroke_scale(steps: list[AncestorStep]) -> float:
    acc = 1.0
    for st in steps:
        if st.scale_strokes:
            acc *= _safe_uniform_scale(st.transform)
    return acc


def _is_similarity_with_scale(m: Transform, k: float) -> bool:
    """True when ``m`` is a similarity (uniform scale/rotation/reflection) of factor ``k``."""
    s = max(abs(m.a), abs(m.b), abs(m.c), abs(m.d), abs(k))
    if s == 0.0:
        return True
    if not math.isfinite(s):
        return False
    a, b, c, d, ks = m.a / s, m.b / s, m.c / s, m.d / s, k / s
    n1 = a * a + b * b
    n2 = c * c + d * d
    dot = a * c + b * d
    k2 = ks * ks
    tol = 1e-9 * max(k2, n1, n2, 1e-30)
    return abs(n1 - k2) <= tol and abs(n2 - k2) <= tol and abs(dot) <= tol


def _relative_frame(
    old_anc: list[AncestorStep], new_anc: list[AncestorStep]
) -> tuple[Transform, float, bool] | None:
    """Return ``(m, k, use_kept)`` for moving from ``old_anc`` to ``new_anc``.
    When ``use_kept`` is True, wrap in ``kept(elem, m, k)`` to preserve Scale
    Strokes OFF; otherwise apply plain ``_apply_frame_change(elem, m)``."""
    i = 0
    limit = min(len(old_anc), len(new_anc))
    while (
        i < limit
        and old_anc[i].scale_strokes == new_anc[i].scale_strokes
        and _near(old_anc[i].transform, new_anc[i].transform)
    ):
        i += 1
    b = _product([s.transform for s in old_anc[i:]])
    c = _product([s.transform for s in new_anc[i:]])
    ident = Transform()
    if _near(c, ident):
        m = b
    else:
        c_inv = c.inverse()
        if c_inv is None:
            return None
        m = c_inv.multiply(b)
    if not _is_finite(m):
        return None
    has_off = any(not s.scale_strokes for s in old_anc[i:]) or any(
        not s.scale_strokes for s in new_anc[i:]
    )
    if not has_off:
        return None if _near(m, ident) else (m, 1.0, False)
    s_old = _stroke_scale(old_anc[i:])
    s_new = _stroke_scale(new_anc[i:])
    if not math.isfinite(s_old) or not math.isfinite(s_new) or s_new == 0.0:
        return None if _near(m, ident) else (m, 1.0, False)
    k = s_old / s_new
    if not math.isfinite(k):
        return None if _near(m, ident) else (m, 1.0, False)
    if abs(k - 1.0) <= 1e-9:
        k = 1.0
    if k == 0.0 or _is_similarity_with_scale(m, k):
        return None if _near(m, ident) else (m, k, False)
    if k != 1.0:
        inv_k = 1.0 / k
        if not math.isfinite(inv_k) or not _is_finite(m.multiply(Transform.scale(inv_k, inv_k))):
            return None if _near(m, ident) else (m, k, False)
    return (m, k, True)


def _has_off_ancestor(doc, moved: dict[ElementPath, list[AncestorStep]]) -> bool:
    from geometry.element import TransformedElem
    for anc in moved.values():
        if any(not s.scale_strokes for s in anc):
            return True
    for p in moved:
        for depth in range(1, len(p)):
            anc = doc.get_element_opt(p[:depth])
            if anc is None:
                break
            if isinstance(anc, TransformedElem) and not anc.scale_strokes:
                return True
    return False


def keep_place_preserving_off(
    doc, moved: dict[ElementPath, list[AncestorStep]]
) -> tuple[object, list[ElementPath]]:
    """Opt-in 4-act ``keep_place`` preserving Scale Strokes OFF wrappers.

    Fast-paths directly to untouched :func:`keep_place` whenever no OFF wrapper
    stands above any moved path in its old or new location. Returns
    ``(new_doc, wrapped_paths)`` where ``wrapped_paths`` (in post-order) lists
    every path newly wrapped in ``TransformedElem`` by ``kept``, so callers can
    append ``RewrapGroup`` remaps and preserve mask/typing focus."""
    if not moved:
        return (doc, [])
    if not _has_off_ancestor(doc, moved):
        plain = {p: [s.transform for s in anc] for p, anc in moved.items()}
        return (keep_place(doc, plain), [])

    from geometry.element import TransformedElem
    from geometry.transformed import kept

    ancestor_prefixes: set[ElementPath] = set()
    for p in moved:
        for depth in range(1, len(p)):
            ancestor_prefixes.add(p[:depth])

    named: dict[str, Transform] = {}
    wrapped_paths: list[ElementPath] = []

    def walk(elem, path: ElementPath, new_anc: list[AncestorStep]):
        own_tf = getattr(elem, "transform", None)
        old_anc = moved.get(path)
        rel = _relative_frame(old_anc, new_anc) if old_anc is not None else None
        if rel is not None:
            m, k, use_kept = rel
            if use_kept and k != 1.0:
                sk = Transform.scale(k, k)
                if not _is_finite(sk) or (own_tf is not None and not _is_finite(sk.multiply(own_tf))):
                    use_kept = False
                    rel = None if _near(m, Transform()) else (m, k, False)
        if rel is not None:
            m, k, use_kept = rel
            eid = getattr(elem, "id", None)
            if eid is not None:
                if use_kept:
                    named.setdefault(eid, Transform() if k == 1.0 else Transform.scale(k, k))
                else:
                    named.setdefault(eid, m)
            child_anc = old_anc + ([AncestorStep(own_tf, True)] if own_tf is not None else [])
        else:
            child_anc = new_anc + ([AncestorStep(own_tf, True)] if own_tf is not None else [])

        updated = elem
        if path in ancestor_prefixes:
            if isinstance(updated, (Group, Layer)):
                kids = updated.children
                new_kids = tuple(
                    walk(c, path + (i,), child_anc) for i, c in enumerate(kids)
                )
                if any(a is not b for a, b in zip(new_kids, kids)):
                    updated = dataclasses.replace(updated, children=new_kids)
            elif isinstance(updated, TransformedElem):
                inner_anc = child_anc + [AncestorStep(updated.matrix, updated.scale_strokes)]
                new_child = walk(updated.child, path + (0,), inner_anc)
                if new_child is not updated.child:
                    updated = dataclasses.replace(updated, child=new_child)

        if rel is not None:
            m, k, use_kept = rel
            if use_kept:
                updated = kept(updated, m, k)
                wrapped_paths.append(path)
            else:
                updated = _apply_frame_change(updated, m)
        return updated

    new_layers = tuple(walk(layer, (i,), []) for i, layer in enumerate(doc.layers))
    new_symbols = doc.symbols
    ident = Transform()
    named = {k: v for k, v in named.items() if not _near(v, ident)}
    if named:
        new_layers = tuple(_compensate_references(layer, named) for layer in new_layers)
        if doc.symbols:
            new_symbols = tuple(_compensate_references(sym, named) for sym in doc.symbols)
    layers_same = all(a is b for a, b in zip(new_layers, doc.layers))
    symbols_same = all(a is b for a, b in zip(new_symbols, doc.symbols))
    if layers_same and symbols_same:
        return (doc, wrapped_paths)
    return (dataclasses.replace(doc, layers=new_layers, symbols=new_symbols), wrapped_paths)


def keep_place_from_moves_preserving_off(
    old_doc, new_doc, moves: list[tuple[ElementPath, ElementPath]]
) -> tuple[object, list[ElementPath]]:
    """Apply :func:`keep_place_preserving_off` given ``(old_path, new_path)`` pairs."""
    moved = {
        new_p: ancestor_steps(old_doc, old_p)
        for old_p, new_p in moves
    }
    return keep_place_preserving_off(new_doc, moved)
