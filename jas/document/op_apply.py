"""The single op dispatcher — ``op_apply`` (OP_LOG.md §4 / §9, Increment 3b-B).

STAGED-ASTERISK: this is the promoted, production-shared form of what was the
``cross_language_test._apply_op`` dispatcher. It is the §4 single-path end-state
built in the increment that needs it. In 3b-B it is adopted from production for
**exactly three replay-safe verbs** — ``select_rect``, ``copy_selection``, and
``move_selection`` — which are the ones ``capture_recipe`` consumes. Those three
populate ``targets:[common.id]`` (Fork 4); EVERY OTHER verb here keeps
``targets`` empty and is reachable only from the cross-language harness (which
shims through this module so harness + production share ONE dispatcher and ONE
``record_op`` site). The other ~30 ``doc.*`` production verbs, the AppState-level
duplicate handlers, the per-frame drag coalescing, and the full 33-verb
unification are explicitly deferred per OP_LOG.md §9.

Production input must never raise, so every param read is hardened: numbers
resolve via ``num_field`` (default 0.0); a missing REQUIRED field (a path, an id,
a transform) early-returns/skips rather than indexing. The harness fixtures
(which always carry well-formed params) replay byte-identically. Mirrors the
Rust ``jas_dioxus/src/document/op_apply.rs``.
"""

from __future__ import annotations

import dataclasses
import re
from typing import Any, NamedTuple

from document.controller import Controller, selection_to_ids
from document.model import Model
from document.op_log import PrimitiveOp


def parse_path(v: Any) -> tuple[int, ...] | None:
    """Parse a JSON array of indices into an element path. Returns ``None`` if
    the field is absent or not an array of whole numbers from 0 up (a malformed
    production payload skips the op rather than raising)."""
    if not isinstance(v, list):
        return None
    out: list[int] = []
    for i in v:
        if isinstance(i, bool) or not isinstance(i, (int, float)) or i < 0 or i % 1 != 0:
            return None
        out.append(int(i))
    return tuple(out)


def str_field(op: dict, key: str) -> str | None:
    """Read a string field, or ``None`` if absent / not a string."""
    v = op.get(key)
    return v if isinstance(v, str) else None


def num_field(op: dict, key: str) -> float:
    """Read an f64 field, defaulting to 0.0 (the non-raising number form)."""
    v = op.get(key)
    if isinstance(v, bool):
        return float(v)
    if isinstance(v, (int, float)):
        return float(v)
    return 0.0


def bool_field(op: dict, key: str) -> bool:
    """Read a bool field, defaulting to False (the non-raising bool form)."""
    v = op.get(key)
    return v if isinstance(v, bool) else False


# ── Value coercion helpers (the non-raising "skip on type mismatch" reads) ──
#
# The P1-P7 verbs carry RESOLVED literals (replay has no eval context). A field
# whose value is the wrong JSON type SKIPS (the inline renderer blocks they
# replace also skipped), so each per-field arm reads through one of these and
# treats ``None`` as "field did not apply". JSON has no separate int/float, so a
# number arrives as int or float; ``_as_num`` accepts both but rejects bool
# (``isinstance(True, int)`` is True in Python, so the guard is explicit).

def _as_num(v: Any) -> float | None:
    if isinstance(v, bool):
        return None
    if isinstance(v, (int, float)):
        return float(v)
    return None


def _as_bool(v: Any) -> bool | None:
    return v if isinstance(v, bool) else None


def _as_str(v: Any) -> str | None:
    return v if isinstance(v, str) else None


def parse_path_list(v: Any) -> list[tuple[int, ...]] | None:
    """Parse a JSON array of index arrays (``[[..],..]``) into a list of paths.
    Returns ``None`` if the value is absent or not an array of arrays of
    non-negative integers (a malformed payload skips the op). An empty top-level
    array yields ``[]`` (the caller treats it as a journal-nothing no-op)."""
    if not isinstance(v, list):
        return None
    out: list[tuple[int, ...]] = []
    for item in v:
        inner = parse_path(item)
        if inner is None:
            return None
        out.append(inner)
    return out


def str_list_field(op: dict, key: str) -> list[str]:
    """Read a JSON array-of-strings field (the ``ids`` payload for the move
    verbs). Non-string entries are dropped; a missing/non-array field yields []."""
    v = op.get(key)
    if not isinstance(v, list):
        return []
    return [x for x in v if isinstance(x, str)]


def parse_transform(v: Any) -> "Transform":
    """Parse a ``transform`` field — a 6-element matrix ``[a,b,c,d,e,f]`` — into a
    :class:`Transform`, defaulting to identity when absent or malformed
    (CONCEPTS.md §10 ``promote``). Hardened: a wrong-length / non-numeric array is
    identity, never an exception. Mirrors the Rust ``parse_transform`` helper."""
    from geometry.element import Transform
    if not isinstance(v, list) or len(v) != 6:
        return Transform()
    m: list[float] = []
    for n in v:
        if isinstance(n, bool) or not isinstance(n, (int, float)):
            m.append(0.0)
        else:
            m.append(float(n))
    return Transform(a=m[0], b=m[1], c=m[2], d=m[3], e=m[4], f=m[5])


# ── P1: print-config field setters (OP_LOG.md §9 Phase P1) ──────────────────
#
# The eight doc.* print-config verbs journal RESOLVED literals through ONE
# shared helper so production and replay mutate byte-identically. Each value is
# a literal (NOT a YAML expr); a type mismatch SKIPS the field (records nothing).
# Python's print structs are FROZEN dataclasses, so a write rebuilds the struct
# via ``dataclasses.replace`` rather than mutating in place — but the field-match
# + type-coerce set is arm-for-arm with the Rust ``apply_print_config_field``.
# Returns the new sub-record (or ``None`` to skip), so the dispatcher only
# records the op on a non-None result.

_PRINT_CONFIG_VERBS = frozenset({
    "set_color_management_field",
    "set_document_setup_field",
    "set_graphics_field",
    "set_marks_and_bleed_field",
    "set_output_field",
    "set_output_ink_field",
    "set_print_preferences_field",
    "set_advanced_field",
})


def apply_print_config_field(
    model: Model, verb: str, field: str, value: Any, index: int
) -> bool:
    """Apply one print-config field setter to ``model.document``. Returns
    ``True`` iff the field matched AND the value coerced (the caller records the
    op only on ``True``). Mirrors the Rust ``apply_print_config_field``."""
    import dataclasses
    from document import print_preferences as pp

    doc = model.document
    as_num = _as_num(value)
    as_bool = _as_bool(value)
    as_str = _as_str(value)

    def enum_or_none(enum_cls, s, default):
        # An enum field accepts only a string; the canonical-from helper maps an
        # unknown string to the default (matching the renderer's tolerance).
        return pp._enum_from_string(enum_cls, s, default) if s is not None else None

    if verb == "set_print_preferences_field":
        p = doc.print_preferences
        updates: dict | None = None
        if field == "preset_name":
            if as_str is not None: updates = {"preset_name": as_str}
        elif field == "printer_name":
            if as_str is not None:
                updates = {"printer_name": None if as_str == "" else as_str}
        elif field == "copies":
            if as_num is not None: updates = {"copies": max(0, int(as_num))}
        elif field == "collate":
            if as_bool is not None: updates = {"collate": as_bool}
        elif field == "reverse_order":
            if as_bool is not None: updates = {"reverse_order": as_bool}
        elif field == "artboard_range_mode":
            if as_str is not None:
                updates = {"artboard_range_mode": pp._enum_from_string(
                    pp.ArtboardRangeMode, as_str, p.artboard_range_mode)}
        elif field == "artboard_range":
            if as_str is not None: updates = {"artboard_range": as_str}
        elif field == "ignore_artboards":
            if as_bool is not None: updates = {"ignore_artboards": as_bool}
        elif field == "skip_blank_artboards":
            if as_bool is not None: updates = {"skip_blank_artboards": as_bool}
        elif field == "media_size":
            if as_str is not None:
                updates = {"media_size": pp._enum_from_string(
                    pp.MediaSize, as_str, p.media_size)}
        elif field == "media_width":
            if as_num is not None: updates = {"media_width": as_num}
        elif field == "media_height":
            if as_num is not None: updates = {"media_height": as_num}
        elif field == "orientation":
            if as_str is not None:
                updates = {"orientation": pp._enum_from_string(
                    pp.Orientation, as_str, p.orientation)}
        elif field == "auto_rotate":
            if as_bool is not None: updates = {"auto_rotate": as_bool}
        elif field == "transverse":
            if as_bool is not None: updates = {"transverse": as_bool}
        elif field == "print_layers":
            if as_str is not None:
                updates = {"print_layers": pp._enum_from_string(
                    pp.PrintLayers, as_str, p.print_layers)}
        elif field == "placement_x":
            if as_num is not None: updates = {"placement_x": as_num}
        elif field == "placement_y":
            if as_num is not None: updates = {"placement_y": as_num}
        elif field == "scaling_mode":
            if as_str is not None:
                updates = {"scaling_mode": pp._enum_from_string(
                    pp.ScalingMode, as_str, p.scaling_mode)}
        elif field == "custom_scale":
            if as_num is not None: updates = {"custom_scale": as_num}
        elif field == "tile_overlap_h":
            if as_num is not None: updates = {"tile_overlap_h": as_num}
        elif field == "tile_overlap_v":
            if as_num is not None: updates = {"tile_overlap_v": as_num}
        elif field == "tile_range":
            if as_str is not None: updates = {"tile_range": as_str}
        if updates is None:
            return False
        new_pp = dataclasses.replace(p, **updates)
        model.document = dataclasses.replace(doc, print_preferences=new_pp)
        return True

    if verb == "set_marks_and_bleed_field":
        m = doc.print_preferences.marks_and_bleed
        updates = None
        if field == "all_printer_marks":
            if as_bool is not None: updates = {"all_printer_marks": as_bool}
        elif field == "trim_marks":
            if as_bool is not None: updates = {"trim_marks": as_bool}
        elif field == "registration_marks":
            if as_bool is not None: updates = {"registration_marks": as_bool}
        elif field == "color_bars":
            if as_bool is not None: updates = {"color_bars": as_bool}
        elif field == "page_information":
            if as_bool is not None: updates = {"page_information": as_bool}
        elif field == "printer_mark_type":
            if as_str is not None:
                updates = {"printer_mark_type": pp._enum_from_string(
                    pp.PrinterMarkType, as_str, m.printer_mark_type)}
        elif field == "trim_mark_weight":
            if as_num is not None: updates = {"trim_mark_weight": as_num}
        elif field == "mark_offset":
            if as_num is not None: updates = {"mark_offset": as_num}
        elif field == "use_document_bleed":
            if as_bool is not None: updates = {"use_document_bleed": as_bool}
        elif field == "bleed_top":
            if as_num is not None: updates = {"bleed_top": as_num}
        elif field == "bleed_right":
            if as_num is not None: updates = {"bleed_right": as_num}
        elif field == "bleed_bottom":
            if as_num is not None: updates = {"bleed_bottom": as_num}
        elif field == "bleed_left":
            if as_num is not None: updates = {"bleed_left": as_num}
        if updates is None:
            return False
        new_m = dataclasses.replace(m, **updates)
        new_pp = dataclasses.replace(doc.print_preferences, marks_and_bleed=new_m)
        model.document = dataclasses.replace(doc, print_preferences=new_pp)
        return True

    if verb == "set_output_field":
        o = doc.print_preferences.output
        updates = None
        if field == "mode":
            if as_str is not None:
                updates = {"mode": pp._enum_from_string(pp.OutputMode, as_str, o.mode)}
        elif field == "emulsion":
            if as_str is not None:
                updates = {"emulsion": pp._enum_from_string(pp.Emulsion, as_str, o.emulsion)}
        elif field == "image_polarity":
            if as_str is not None:
                updates = {"image_polarity": pp._enum_from_string(
                    pp.ImagePolarity, as_str, o.image_polarity)}
        elif field == "printer_resolution":
            if as_str is not None: updates = {"printer_resolution": as_str}
        elif field == "convert_spot_to_process":
            if as_bool is not None: updates = {"convert_spot_to_process": as_bool}
        elif field == "overprint_black":
            if as_bool is not None: updates = {"overprint_black": as_bool}
        if updates is None:
            return False
        new_o = dataclasses.replace(o, **updates)
        new_pp = dataclasses.replace(doc.print_preferences, output=new_o)
        model.document = dataclasses.replace(doc, print_preferences=new_pp)
        return True

    if verb == "set_output_ink_field":
        o = doc.print_preferences.output
        if index < 0 or index >= len(o.inks):
            return False
        ink = o.inks[index]
        updates = None
        if field == "print":
            if as_bool is not None: updates = {"print": as_bool}
        elif field == "frequency":
            if as_num is not None: updates = {"frequency": as_num}
        elif field == "angle":
            if as_num is not None: updates = {"angle": as_num}
        elif field == "dot_shape":
            if as_str is not None:
                updates = {"dot_shape": pp._enum_from_string(
                    pp.DotShape, as_str, ink.dot_shape)}
        elif field == "name":
            if as_str is not None: updates = {"name": as_str}
        if updates is None:
            return False
        new_ink = dataclasses.replace(ink, **updates)
        new_inks = o.inks[:index] + (new_ink,) + o.inks[index + 1:]
        new_o = dataclasses.replace(o, inks=new_inks)
        new_pp = dataclasses.replace(doc.print_preferences, output=new_o)
        model.document = dataclasses.replace(doc, print_preferences=new_pp)
        return True

    if verb == "set_graphics_field":
        g = doc.print_preferences.graphics
        updates = None
        if field == "flatness":
            if as_num is not None: updates = {"flatness": as_num}
        elif field == "font_download":
            if as_str is not None:
                updates = {"font_download": pp._enum_from_string(
                    pp.FontDownload, as_str, g.font_download)}
        elif field == "postscript_level":
            if as_str is not None:
                updates = {"postscript_level": pp._enum_from_string(
                    pp.PostScriptLevel, as_str, g.postscript_level)}
        elif field == "data_format":
            if as_str is not None:
                updates = {"data_format": pp._enum_from_string(
                    pp.DataFormat, as_str, g.data_format)}
        elif field == "compatible_gradient_printing":
            if as_bool is not None: updates = {"compatible_gradient_printing": as_bool}
        elif field == "raster_effects_resolution":
            if as_num is not None: updates = {"raster_effects_resolution": as_num}
        if updates is None:
            return False
        new_g = dataclasses.replace(g, **updates)
        new_pp = dataclasses.replace(doc.print_preferences, graphics=new_g)
        model.document = dataclasses.replace(doc, print_preferences=new_pp)
        return True

    if verb == "set_color_management_field":
        c = doc.print_preferences.color_management
        updates = None
        if field == "document_profile":
            if as_str is not None: updates = {"document_profile": as_str}
        elif field == "color_handling":
            if as_str is not None:
                updates = {"color_handling": pp._enum_from_string(
                    pp.ColorHandling, as_str, c.color_handling)}
        elif field == "printer_profile":
            if as_str is not None: updates = {"printer_profile": as_str}
        elif field == "rendering_intent":
            if as_str is not None:
                updates = {"rendering_intent": pp._enum_from_string(
                    pp.RenderingIntent, as_str, c.rendering_intent)}
        elif field == "preserve_rgb_numbers":
            if as_bool is not None: updates = {"preserve_rgb_numbers": as_bool}
        if updates is None:
            return False
        new_c = dataclasses.replace(c, **updates)
        new_pp = dataclasses.replace(doc.print_preferences, color_management=new_c)
        model.document = dataclasses.replace(doc, print_preferences=new_pp)
        return True

    if verb == "set_advanced_field":
        a = doc.print_preferences.advanced
        updates = None
        if field == "print_as_bitmap":
            if as_bool is not None: updates = {"print_as_bitmap": as_bool}
        elif field == "overprint_flattener_preset":
            if as_str is not None:
                updates = {"overprint_flattener_preset": pp._enum_from_string(
                    pp.FlattenerPreset, as_str, a.overprint_flattener_preset)}
        if updates is None:
            return False
        new_a = dataclasses.replace(a, **updates)
        new_pp = dataclasses.replace(doc.print_preferences, advanced=new_a)
        model.document = dataclasses.replace(doc, print_preferences=new_pp)
        return True

    if verb == "set_document_setup_field":
        d = doc.document_setup
        updates = None
        if field == "bleed_top":
            if as_num is not None: updates = {"bleed_top": as_num}
        elif field == "bleed_right":
            if as_num is not None: updates = {"bleed_right": as_num}
        elif field == "bleed_bottom":
            if as_num is not None: updates = {"bleed_bottom": as_num}
        elif field == "bleed_left":
            if as_num is not None: updates = {"bleed_left": as_num}
        elif field == "bleed_uniform":
            if as_bool is not None: updates = {"bleed_uniform": as_bool}
        elif field == "show_images_outline":
            if as_bool is not None: updates = {"show_images_outline": as_bool}
        elif field == "highlight_substituted_glyphs":
            if as_bool is not None: updates = {"highlight_substituted_glyphs": as_bool}
        elif field == "simulate_colored_paper":
            if as_bool is not None: updates = {"simulate_colored_paper": as_bool}
        elif field == "discard_white_overprint":
            if as_bool is not None: updates = {"discard_white_overprint": as_bool}
        elif field == "page_isolated_blending":
            if as_bool is not None: updates = {"page_isolated_blending": as_bool}
        elif field == "page_knockout_group":
            if as_bool is not None: updates = {"page_knockout_group": as_bool}
        elif field == "grid_size":
            if as_num is not None: updates = {"grid_size": as_num}
        elif field == "grid_color":
            if as_str is not None: updates = {"grid_color": as_str}
        elif field == "paper_color":
            if as_str is not None: updates = {"paper_color": as_str}
        elif field == "transparency_flattener_preset":
            if as_str is not None:
                updates = {"transparency_flattener_preset": pp._enum_from_string(
                    pp.FlattenerPreset, as_str, d.transparency_flattener_preset)}
        if updates is None:
            return False
        new_d = dataclasses.replace(d, **updates)
        model.document = dataclasses.replace(doc, document_setup=new_d)
        return True

    return False


# ── P2/P3: artboard verbs (OP_LOG.md §9 Phases P2-P3) ───────────────────────
#
# Artboards live in ``document.artboards`` (String ids), NOT the element tree.
# Each carries RESOLVED literals; the id-minting verbs (create/duplicate) read
# the already-minted id VERBATIM and NEVER mint / tap entropy / collision-retry
# on replay (VALUE-IN-OP). A no-op edit (type mismatch / missing id / boundary
# swap / missing source) journals nothing. Mirrors the Rust artboard helpers.

_ARTBOARD_FIELD_TYPES = {
    "name": "str", "x": "num", "y": "num", "width": "num", "height": "num",
    "fill": "str", "show_center_mark": "bool", "show_cross_hairs": "bool",
    "show_video_safe_areas": "bool", "video_ruler_pixel_aspect_ratio": "num",
}


def _artboard_field_update(field: str, value: Any) -> dict | None:
    """Coerce one RESOLVED artboard field literal to a replace-kwargs dict, or
    ``None`` on a type mismatch / unknown field. The field set + types mirror the
    Rust ``apply_set_artboard_field`` / ``apply_artboard_field_in_place``."""
    kind = _ARTBOARD_FIELD_TYPES.get(field)
    if kind is None:
        return None
    if kind == "num":
        n = _as_num(value)
        return {field: n} if n is not None else None
    if kind == "bool":
        b = _as_bool(value)
        return {field: b} if b is not None else None
    # str (name / fill — fill stays a plain string in this app, matching
    # ArtboardFill = str).
    s = _as_str(value)
    return {field: s} if s is not None else None


def apply_set_artboard_field(model: Model, id: str, field: str, value: Any) -> bool:
    """Apply one field of one artboard (by id). Returns ``True`` iff the artboard
    exists AND the field matched AND the value coerced. Mirrors the Rust
    ``apply_set_artboard_field``."""
    import dataclasses
    doc = model.document
    idx = next((i for i, a in enumerate(doc.artboards) if a.id == id), None)
    if idx is None:
        return False
    updates = _artboard_field_update(field, value)
    if updates is None:
        return False
    new_ab = dataclasses.replace(doc.artboards[idx], **updates)
    new_abs = doc.artboards[:idx] + (new_ab,) + doc.artboards[idx + 1:]
    model.document = dataclasses.replace(doc, artboards=new_abs)
    return True


def apply_set_artboard_options_field(model: Model, field: str, value: Any) -> bool:
    """Apply one document-global artboard-options field (bool only). Returns
    ``True`` iff the field matched and the value coerced to a bool."""
    import dataclasses
    b = _as_bool(value)
    if b is None:
        return False
    if field not in ("fade_region_outside_artboard", "update_while_dragging"):
        return False
    new_opts = dataclasses.replace(model.document.artboard_options, **{field: b})
    model.document = dataclasses.replace(model.document, artboard_options=new_opts)
    return True


def apply_delete_artboard_by_id(model: Model, id: str) -> bool:
    """Delete the artboard whose id == ``id``. Returns ``True`` iff one was
    removed (a missing id is a journal-nothing no-op)."""
    import dataclasses
    doc = model.document
    new_abs = tuple(a for a in doc.artboards if a.id != id)
    if len(new_abs) == len(doc.artboards):
        return False
    model.document = dataclasses.replace(doc, artboards=new_abs)
    return True


def _move_artboards_in_place(artboards: list, selected_ids: list[str], down: bool) -> bool:
    """Swap-with-neighbor-skipping-selected for Move Up/Down (ARTBOARDS.md
    §Reordering), in place on the list. Returns ``True`` iff any swap occurred.
    Mirrors the Rust ``move_artboards_up_in_place`` / ``_down_in_place``."""
    selected = set(selected_ids)
    changed = False
    n = len(artboards)
    indices = range(n - 1, -1, -1) if down else range(n)
    for i in indices:
        if artboards[i].id not in selected:
            continue
        nbr = i + 1 if down else i - 1
        if nbr < 0 or nbr >= n:
            continue
        if artboards[nbr].id in selected:
            continue
        artboards[i], artboards[nbr] = artboards[nbr], artboards[i]
        changed = True
    return changed


def apply_move_artboards(model: Model, ids: list[str], down: bool) -> bool:
    """Apply Move Up/Down to ``model``'s artboards. Returns ``True`` iff any
    swap occurred."""
    import dataclasses
    abs_list = list(model.document.artboards)
    if not _move_artboards_in_place(abs_list, ids, down):
        return False
    model.document = dataclasses.replace(model.document, artboards=tuple(abs_list))
    return True


def apply_move_artboards_to(model: Model, ids: list[str], index: int) -> bool:
    """Move the artboards ``ids``, in the order they stand in, to the place before
    the artboard at ``index`` of the list as it is; the list's length is the end
    (ARTBOARDS.md, Reordering). An id that names none is passed over. ``False``
    when nothing moves or ``index`` is no place. Mirrors the Rust
    ``move_artboards_to``."""
    import dataclasses
    abs_ = model.document.artboards
    if not 0 <= index <= len(abs_):
        return False
    moved = (tuple(a for a in abs_[:index] if a.id not in ids)
             + tuple(a for a in abs_ if a.id in ids)
             + tuple(a for a in abs_[index:] if a.id not in ids))
    if [a.id for a in moved] == [a.id for a in abs_]:
        return False
    model.document = dataclasses.replace(model.document, artboards=moved)
    return True


def apply_create_artboard(model: Model, id: str, fields: Any) -> None:
    """Append a new artboard with the GIVEN (already-minted) ``id``, applying the
    RESOLVED ``fields`` overrides. ``id`` is taken VERBATIM — no minting, no
    collision-retry, no entropy. A type mismatch on any field SKIPS that field.
    Always an effective change. Mirrors the Rust ``apply_create_artboard``."""
    import dataclasses
    from document.artboard import Artboard
    ab = Artboard.default_with_id(id)
    if isinstance(fields, dict):
        updates: dict = {}
        for field, value in fields.items():
            u = _artboard_field_update(field, value)
            if u is not None:
                updates.update(u)
        if updates:
            ab = dataclasses.replace(ab, **updates)
    model.document = dataclasses.replace(
        model.document, artboards=model.document.artboards + (ab,))


def apply_duplicate_artboard(
    model: Model, source_id: str, new_id: str, name: str, ox: float, oy: float,
    artwork=(),
) -> bool:
    """Clone the artboard ``source_id``, assign the GIVEN ``new_id`` and ``name``
    VERBATIM, and offset by ``(ox, oy)``. Returns ``True`` iff the source existed
    (a missing source is a journal-nothing no-op). ``artwork`` names the elements
    that are copied with it, moved by the same offset
    (``artboard_artwork.artwork_on_artboard``); an op without the field copies
    none, as they were written until 2026-12-29. Mirrors the Rust
    ``apply_duplicate_artboard``."""
    import dataclasses
    doc = model.document
    source = next((a for a in doc.artboards if a.id == source_id), None)
    if source is None:
        return False
    dup = dataclasses.replace(
        source, id=new_id, name=name, x=source.x + ox, y=source.y + oy)
    from document.artboard_artwork import layers_with_copies
    model.document = dataclasses.replace(
        doc, artboards=doc.artboards + (dup,), layers=layers_with_copies(doc, artwork, ox, oy))
    return True


# ── P4/P5: structural + wrapping verbs (OP_LOG.md §9 Phases P4-P5) ──────────
#
# These mutate the ELEMENT TREE. The inserting verbs use VALUE-IN-OP at full
# strength: the op carries the WHOLE element as LITERAL serde JSON, deserialized
# on replay and inserted byte-identically (the clone keeps whatever id it had).
# Python has no derived Codable for the externally-tagged ``Element``, so
# ``parse_element`` converts the Rust serde shape (``{"Rect":{...}}``) to the
# canonical test_json flat dict the existing ``parse_element_json`` consumes,
# then delegates. The wrapping verbs are MULTI-STEP (collect, reverse-delete,
# build container, insert) replayed as ONE op. Mirrors the Rust P4/P5 helpers.


def _serde_color_to_test_json(v: Any) -> dict | None:
    """Rust serde Color (``{"Rgb":{r,g,b,a}}``) -> test_json flat (``{r,g,b,a,
    space}``)."""
    if not isinstance(v, dict) or len(v) != 1:
        return None
    tag, body = next(iter(v.items()))
    if not isinstance(body, dict):
        return None
    space = {"Rgb": "rgb", "Hsb": "hsb", "Cmyk": "cmyk"}.get(tag)
    if space is None:
        return None
    out = dict(body)
    out["space"] = space
    return out


def _serde_fill_to_test_json(v: Any) -> dict | None:
    if not isinstance(v, dict):
        return None
    out: dict = {}
    color = _serde_color_to_test_json(v.get("color"))
    if color is not None:
        out["color"] = color
    out["opacity"] = v.get("opacity")
    return out


def _serde_stroke_to_test_json(v: Any) -> dict | None:
    if not isinstance(v, dict):
        return None
    out: dict = {}
    color = _serde_color_to_test_json(v.get("color"))
    if color is not None:
        out["color"] = color
    out["width"] = v.get("width")
    if isinstance(v.get("linecap"), str):
        out["linecap"] = v["linecap"]
    if isinstance(v.get("linejoin"), str):
        out["linejoin"] = v["linejoin"]
    out["opacity"] = v.get("opacity")
    return out


def _serde_common_to_test_json(common: Any) -> dict:
    """Rust serde ``common`` block -> the test_json flat common fields the
    ``_parse_common`` reader consumes (locked / opacity / transform / visibility
    / name / id). serde Visibility is PascalCase; test_json wants lowercase."""
    d: dict = {}
    if not isinstance(common, dict):
        return d
    d["opacity"] = common.get("opacity")
    d["locked"] = common.get("locked")
    v = common.get("visibility")
    if isinstance(v, str):
        d["visibility"] = v.lower()
    d["transform"] = common.get("transform")  # null or {a..f} (same shape)
    if "name" in common:
        d["name"] = common.get("name")
    if "id" in common:
        d["id"] = common.get("id")
    return d


def _serde_element_to_test_json(el: Any) -> dict | None:
    """Rust serde externally-tagged element JSON (``{"Rect":{...}}``,
    ``{"Layer":{...}}``, ``{"Group":{...}}``) -> the canonical test_json flat
    dict. Returns ``None`` for an unrecognized variant tag (a malformed payload
    skips the op). Only the variants the shared structural fixtures carry are
    mapped (Rect, Layer, Group + nested children). Mirrors the Swift
    ``serdeElementToTestJson``."""
    if not isinstance(el, dict) or len(el) != 1:
        return None
    tag, fields = next(iter(el.items()))
    if not isinstance(fields, dict):
        return None
    if tag == "Rect":
        d = _serde_common_to_test_json(fields.get("common"))
        d["type"] = "rect"
        for k in ("x", "y", "width", "height", "rx", "ry"):
            d[k] = fields.get(k)
        fill = _serde_fill_to_test_json(fields.get("fill"))
        d["fill"] = fill  # None ⇒ null fill (parsed as None)
        d["stroke"] = _serde_stroke_to_test_json(fields.get("stroke"))
        return d
    if tag in ("Layer", "Group"):
        d = _serde_common_to_test_json(fields.get("common"))
        d["type"] = "layer" if tag == "Layer" else "group"
        d["children"] = _serde_children_to_test_json(fields.get("children"))
        return d
    return None


def _serde_children_to_test_json(v: Any) -> list:
    if not isinstance(v, list):
        return []
    out = []
    for c in v:
        conv = _serde_element_to_test_json(c)
        if conv is not None:
            out.append(conv)
    return out


def parse_element(op: dict):
    """Deserialize the ``element`` op param (Rust serde externally-tagged JSON)
    into an Element. Returns ``None`` if the field is absent or is not a
    recognized variant (a malformed payload skips the op). Mirrors the Rust
    ``parse_element`` (serde_json::from_value) via the Swift conversion strategy.

    VALUE-IN-OP — production fast path (OP_LOG.md §9): the cross-language
    fixtures carry ``element`` as a serde-externally-tagged dict (the portable,
    disk-shareable form Rust emits via ``serde_json::to_value``); the PYTHON
    production handlers (``doc.insert_after`` / ``doc.insert_at``) already hold an
    in-memory :class:`Element` (Python's :class:`Layer` / :class:`Group` /
    :class:`Path` ... built by a preceding NON-journaled ``doc.clone_at`` /
    ``doc.create_layer`` binder), so they pass that ``Element`` VERBATIM under the
    SAME ``element`` key. This fast path returns it directly — additive and
    fixture-neutral (a fixture never stores a live Element value), so the
    byte-gated dispatch arms are unchanged. The in-process journal replays the
    same op dict (which holds the Element), so checkpoint_equivalence holds in
    process. Mirrors the Swift ``parseSerdeElement`` fast path."""
    from geometry.element import Element
    from geometry.test_json import parse_element_json
    el = op.get("element")
    if isinstance(el, Element):
        return el
    conv = _serde_element_to_test_json(el)
    if conv is None:
        return None
    try:
        return parse_element_json(conv)
    except Exception:
        return None


def _element_id(el) -> str | None:
    return getattr(el, "id", None)


def _remap_path_after_delete(
    path: tuple[int, ...], del_path: tuple[int, ...]
) -> tuple[int, ...] | None:
    """New path for ``path`` after deleting ``del_path``, or ``None`` if deleted."""
    if len(path) >= len(del_path) and path[:len(del_path)] == del_path:
        return None
    parent = del_path[:-1]
    d = del_path[-1]
    k = len(parent)
    if len(path) > k and path[:k] == parent and path[k] > d:
        return path[:k] + (path[k] - 1,) + path[k + 1:]
    return path


def _remap_path_after_insert(
    path: tuple[int, ...], parent: tuple[int, ...], index: int
) -> tuple[int, ...]:
    """New path for ``path`` after inserting one child at ``parent + (index,)``."""
    k = len(parent)
    if len(path) > k and path[:k] == parent and path[k] >= index:
        return path[:k] + (path[k] + 1,) + path[k + 1:]
    return path


class PathRemap:
    """Map from old document paths to new document paths after a structural edit,
    paired with its exact inverse for undo."""

    def __init__(self, fn, inv_fn=None):
        self._fn = fn
        self._inv_fn = inv_fn

    def map_path(self, path: tuple[int, ...]) -> tuple[int, ...] | None:
        return self._fn(path)

    def __call__(self, path: tuple[int, ...]) -> tuple[int, ...] | None:
        return self._fn(path)

    def inverse(self) -> "PathRemap":
        if self._inv_fn is None:
            return PathRemap(lambda p: p, lambda p: p)
        return PathRemap(self._inv_fn, self._fn)

    @classmethod
    def delete(cls, del_path: tuple[int, ...]) -> "PathRemap":
        parent = del_path[:-1]
        d = del_path[-1]
        return cls(
            lambda p: _remap_path_after_delete(p, del_path),
            lambda p: _remap_path_after_insert(p, parent, d),
        )

    @classmethod
    def delete_many(cls, deleted_paths: list[tuple[int, ...]]) -> "PathRemap":
        """Sequence of deletions applied in order (each path resolved against
        the tree as it stood right before that deletion). Exact inverse applies
        the corresponding insertions in reverse order."""
        ds = tuple(deleted_paths)

        def fwd(p: tuple[int, ...]) -> tuple[int, ...] | None:
            q: tuple[int, ...] | None = p
            for d in ds:
                q = _remap_path_after_delete(q, d)
                if q is None:
                    return None
            return q

        def inv(p: tuple[int, ...]) -> tuple[int, ...] | None:
            q = p
            for d in reversed(ds):
                if d:
                    q = _remap_path_after_insert(q, d[:-1], d[-1])
            return q

        return cls(fwd, inv)

    @classmethod
    def insert_many(cls, inserted_paths: list[tuple[int, ...]]) -> "PathRemap":
        """Sequence of insertions applied in execution order (each path is the
        landed path of that insertion). Exact inverse deletes them in reverse order."""
        ins = tuple(inserted_paths)

        def fwd(p: tuple[int, ...]) -> tuple[int, ...] | None:
            q = p
            for ip in ins:
                if ip:
                    q = _remap_path_after_insert(q, ip[:-1], ip[-1])
            return q

        def inv(p: tuple[int, ...]) -> tuple[int, ...] | None:
            q: tuple[int, ...] | None = p
            for ip in reversed(ins):
                if ip:
                    q = _remap_path_after_delete(q, ip)
                    if q is None:
                        return None
            return q

        return cls(fwd, inv)

    @classmethod
    def sequence(cls, steps: list["PathRemap"]) -> "PathRemap":
        """Compose a sequence of remaps applied in order, with exact reverse inverse."""
        seq = tuple(steps)

        def fwd(p: tuple[int, ...]) -> tuple[int, ...] | None:
            cur: tuple[int, ...] | None = p
            for rm in seq:
                cur = rm.map_path(cur)
                if cur is None:
                    return None
            return cur

        def inv(p: tuple[int, ...]) -> tuple[int, ...] | None:
            cur: tuple[int, ...] | None = p
            for rm in reversed(seq):
                cur = rm.inverse().map_path(cur)
                if cur is None:
                    return None
            return cur

        return cls(fwd, inv)

    @classmethod
    def clear_all(cls) -> "PathRemap":
        """Whole-document replacement (e.g. Revert): closes every open focus path."""
        return cls(lambda _p: None, lambda _p: None)

    @classmethod
    def clear_subtree(cls, path: tuple[int, ...]) -> "PathRemap":
        """Subtree moved off-canvas (e.g. Make Symbol): closes focus on ``path``
        and any descendant, leaving all other paths untouched."""
        prefix = tuple(path)
        n = len(prefix)

        def drop_under(p: tuple[int, ...]) -> tuple[int, ...] | None:
            if len(p) >= n and p[:n] == prefix:
                return None
            return p

        return cls(drop_under, drop_under)

    @classmethod
    def insert(cls, parent: tuple[int, ...], index: int) -> "PathRemap":
        ins_path = parent + (index,)
        return cls(
            lambda p: _remap_path_after_insert(p, parent, index),
            lambda p: _remap_path_after_delete(p, ins_path),
        )

    @classmethod
    def unpack_group(
        cls,
        path: tuple[int, ...],
        child_count: int,
        target: tuple[int, ...] | None = None,
    ) -> "PathRemap":
        land = path if target is None else target
        parent = land[:-1]
        g = land[-1]
        k = len(parent)
        n = child_count

        def fwd(p: tuple[int, ...]) -> tuple[int, ...] | None:
            if len(p) > len(path) and p[:len(path)] == path:
                return parent + (g + p[len(path)],) + p[len(path) + 1:]
            if len(p) >= len(land) and p[:len(land)] == land:
                return None
            if len(p) > k and p[:k] == parent and p[k] > g:
                return p[:k] + (p[k] - 1 + n,) + p[k + 1:]
            return p

        def inv(p: tuple[int, ...]) -> tuple[int, ...] | None:
            if len(p) > k and p[:k] == parent:
                if g <= p[k] < g + n:
                    return path + (p[k] - g,) + p[k + 1:]
                if p[k] >= g + n:
                    return p[:k] + (p[k] - n + 1,) + p[k + 1:]
            return p

        return cls(fwd, inv)

    @classmethod
    def wrap_in_group(
        cls,
        removed: list[tuple[int, ...]],
        insert_parent: tuple[int, ...],
        insert_index: int,
        deleted_rev: list[tuple[int, ...]] | None = None,
    ) -> "PathRemap":
        rem = tuple(removed)
        del_rev = tuple(deleted_rev) if deleted_rev is not None else tuple(reversed(rem))
        group_path = insert_parent + (insert_index,)

        def fwd(p: tuple[int, ...]) -> tuple[int, ...] | None:
            for j, r in enumerate(rem):
                if len(p) >= len(r) and p[:len(r)] == r:
                    return group_path + (j,) + p[len(r):]
            q: tuple[int, ...] | None = p
            for d in del_rev:
                q = _remap_path_after_delete(q, d)
                if q is None:
                    return None
            return _remap_path_after_insert(q, insert_parent, insert_index)

        def inv(p: tuple[int, ...]) -> tuple[int, ...] | None:
            if p == group_path:
                return None
            if len(p) > len(group_path) and p[:len(group_path)] == group_path:
                j = p[len(group_path)]
                if 0 <= j < len(rem):
                    return rem[j] + p[len(group_path) + 1:]
                return None
            q = _remap_path_after_delete(p, group_path)
            if q is None:
                return None
            for d in reversed(del_rev):
                q = _remap_path_after_insert(q, d[:-1], d[-1])
            return q

        return cls(fwd, inv)

    @classmethod
    def wrap_in_layer(
        cls,
        removed: list[tuple[int, ...]],
        new_layer_index: int,
        deleted_rev: list[tuple[int, ...]] | None = None,
    ) -> "PathRemap":
        rem = tuple(removed)
        del_rev = tuple(deleted_rev) if deleted_rev is not None else tuple(reversed(rem))
        layer_path = (new_layer_index,)

        def fwd(p: tuple[int, ...]) -> tuple[int, ...] | None:
            for j, r in enumerate(rem):
                if len(p) >= len(r) and p[:len(r)] == r:
                    return (new_layer_index, j) + p[len(r):]
            q: tuple[int, ...] | None = p
            for d in del_rev:
                q = _remap_path_after_delete(q, d)
                if q is None:
                    return None
            return q

        def inv(p: tuple[int, ...]) -> tuple[int, ...] | None:
            if p == layer_path:
                return None
            if len(p) >= 2 and p[0] == new_layer_index:
                j = p[1]
                if 0 <= j < len(rem):
                    return rem[j] + p[2:]
                return None
            q = _remap_path_after_delete(p, layer_path)
            if q is None:
                return None
            for d in reversed(del_rev):
                q = _remap_path_after_insert(q, d[:-1], d[-1])
            return q

        return cls(fwd, inv)

    @classmethod
    def move_elements(
        cls,
        roots: list[tuple[int, ...]],
        at: tuple[int, ...],
        index: int,
    ) -> "PathRemap":
        rts = tuple(roots)
        k = len(at)
        landed = tuple(at + (index + j,) for j in range(len(rts)))

        def fwd(p: tuple[int, ...]) -> tuple[int, ...] | None:
            for j, r in enumerate(rts):
                if len(p) >= len(r) and p[:len(r)] == r:
                    return landed[j] + p[len(r):]
            q: tuple[int, ...] | None = p
            for r in reversed(rts):
                q = _remap_path_after_delete(q, r)
                if q is None:
                    return None
            if len(q) > k and q[:k] == at and q[k] >= index:
                return q[:k] + (q[k] + len(rts),) + q[k + 1:]
            return q

        def inv(p: tuple[int, ...]) -> tuple[int, ...] | None:
            for j, lp in enumerate(landed):
                if len(p) >= len(lp) and p[:len(lp)] == lp:
                    return rts[j] + p[len(lp):]
            q: tuple[int, ...] | None = p
            for lp in reversed(landed):
                q = _remap_path_after_delete(q, lp)
                if q is None:
                    return None
            for r in rts:
                q = _remap_path_after_insert(q, r[:-1], r[-1])
            return q

        return cls(fwd, inv)


def _remap_selection_and_layer(old_doc, new_doc, map_path) -> tuple:
    """Carry ``old_doc.selection`` and ``old_doc.selected_layer`` onto ``new_doc``
    via ``map_path``: each surviving selected element keeps its new path, deleted
    elements leave the selection, and ``selected_layer`` tracks its top-level
    layer (clamped if that layer was deleted). What has come into a selected
    container is selected with it and loses its own entry. Returns ``(updated_doc, remap)``
    where ``remap`` maps any old path to its new path (or ``None`` if deleted)."""
    import dataclasses
    from document.document import Selection
    remap = map_path if isinstance(map_path, PathRemap) else PathRemap(map_path)
    new_sel = []
    for es in old_doc.selection:
        mapped = remap.map_path(es.path)
        if mapped is not None:
            new_sel.append(dataclasses.replace(es, path=mapped))
    if not new_doc.layers:
        new_layer = 0
    else:
        mapped_layer = remap.map_path((old_doc.selected_layer,))
        if mapped_layer is not None and mapped_layer:
            new_layer = min(mapped_layer[0], len(new_doc.layers) - 1)
        else:
            new_layer = min(old_doc.selected_layer, len(new_doc.layers) - 1)
    updated = dataclasses.replace(
        new_doc, selection=Selection(new_sel).outermost(), selected_layer=new_layer
    )
    return updated, remap


def insert_element_at(model: Model, parent_path: tuple[int, ...], index: int, element) -> list[str]:
    """Insert ``element`` at ``index`` under ``parent_path`` (an empty
    ``parent_path`` inserts into the top-level ``layers`` array). The element is
    taken VERBATIM (value-in-op). Returns the inserted element's id (if any) for
    targets. Mirrors the Rust ``apply_insert_element_at``."""
    import dataclasses
    targets = [eid] if (eid := _element_id(element)) is not None else []
    doc = model.document
    if not parent_path:
        idx = min(index, len(doc.layers))
        new_layers = doc.layers[:idx] + (element,) + doc.layers[idx:]
        new_doc = dataclasses.replace(doc, layers=new_layers)
        remapped, remap = _remap_selection_and_layer(
            doc, new_doc, PathRemap.insert((), idx)
        )
        model.edit_document_with_remap(remapped, remap)
    else:
        parent_elem = doc.get_element_opt(parent_path)
        parent_kids = getattr(parent_elem, "children", None)
        if parent_kids is None:
            model.edit_document(doc)
            return targets
        actual_idx = min(index, len(parent_kids))
        # Build the full path to the insertion slot, then reuse the Document's
        # insert-at-path semantics (insert BEFORE the element currently there).
        insert_path = parent_path + (index,)
        new_doc = _document_insert_element_at(doc, insert_path, element)
        remapped, remap = _remap_selection_and_layer(
            doc, new_doc, PathRemap.insert(parent_path, actual_idx)
        )
        model.edit_document_with_remap(remapped, remap)
    return targets


def _document_insert_element_at(doc, path: tuple[int, ...], element):
    """Insert ``element`` BEFORE the position ``path`` (the slot the new element
    will occupy). Top-level inserts go into ``layers``; nested inserts recurse
    into the group at ``path[:-1]``. A TransformedElem never gains a direct
    sibling (no-op at len(rest) == 1), but deeper paths descend through slot 0.
    Mirrors the Rust ``Document::insert_element_at``."""
    import dataclasses
    from geometry.element import Group, TransformedElem
    if len(path) == 1:
        idx = min(path[0], len(doc.layers))
        new_layers = doc.layers[:idx] + (element,) + doc.layers[idx:]
        return dataclasses.replace(doc, layers=new_layers)

    def insert_in_group(node, rest):
        if isinstance(node, TransformedElem):
            if len(rest) == 1 or rest[0] != 0:
                return node
            return dataclasses.replace(node, child=insert_in_group(node.child, rest[1:]))
        if not isinstance(node, Group):
            return node
        children = list(node.children)
        if len(rest) == 1:
            idx = min(rest[0], len(children))
            children.insert(idx, element)
        elif 0 <= rest[0] < len(children):
            child = children[rest[0]]
            children[rest[0]] = insert_in_group(child, rest[1:])
        return dataclasses.replace(node, children=tuple(children))

    new_layers = list(doc.layers)
    new_layers[path[0]] = insert_in_group(doc.layers[path[0]], path[1:])
    return dataclasses.replace(doc, layers=tuple(new_layers))


def apply_delete_element_at(model: Model, path: tuple[int, ...]) -> tuple[bool, list[str]]:
    """Delete the element at ``path``. Returns ``(changed, targets)``: ``changed``
    is ``False`` (no-op, journals nothing) when ``path`` resolves to nothing.
    Mirrors the Rust ``apply_delete_element_at``."""
    doc = model.document
    try:
        existing = doc.get_element(path)
    except (ValueError, IndexError, KeyError):
        return (False, [])
    targets = [eid] if (eid := _element_id(existing)) is not None else []
    actual_del = doc.deletion_target(path)
    new_doc = doc.delete_element(path)
    remapped, remap = _remap_selection_and_layer(
        doc, new_doc, PathRemap.delete(actual_del)
    )
    model.edit_document_with_remap(remapped, remap)
    return (True, targets)


def apply_delete_selection(model: Model) -> tuple[bool, list[str]]:
    """Delete every selected element. Returns the pre-deletion selection ids and
    ``True`` iff the selection was non-empty. Mirrors the Rust
    ``apply_delete_selection``."""
    doc = model.document
    if not doc.selection:
        return (False, [])
    targets = selection_to_ids(doc)
    candidates = sorted(
        {doc.deletion_target(es.path) for es in doc.selection if doc.get_element_opt(es.path) is not None},
        reverse=True,
    )
    deleted: list[tuple[int, ...]] = []
    cur = doc
    for p in candidates:
        if cur.get_element_opt(p) is not None:
            actual = cur.deletion_target(p)
            deleted.append(actual)
            cur = cur.delete_element(p)
    model.edit_document_with_remap(doc.delete_selection(), PathRemap.delete_many(deleted))
    return (True, targets)


def apply_insert_element_after(model: Model, path: tuple[int, ...], element) -> list[str]:
    """Insert ``element`` immediately after ``path`` (value-in-op). Returns the
    inserted element's id (if any). Mirrors the Rust
    ``apply_insert_element_after``."""
    from geometry.element import Group
    targets = [eid] if (eid := _element_id(element)) is not None else []
    doc = model.document
    new_doc = doc.insert_element_after(path, element)
    if path:
        parent = path[:-1]
        can_insert = (not parent) or isinstance(doc.get_element_opt(parent), Group)
        if can_insert:
            ins_idx = path[-1] + 1
            remapped, remap = _remap_selection_and_layer(
                doc, new_doc, PathRemap.insert(parent, ins_idx)
            )
            model.edit_document_with_remap(remapped, remap)
        else:
            model.edit_document(new_doc)
    else:
        model.document = new_doc
    return targets


def _collect_children_for_wrap(doc, paths: list[tuple[int, ...]]):
    """Collect (in sorted document order) clones of the elements at ``paths``,
    their ids, and the resolved sorted paths. A path that resolves to nothing is dropped.
    Mirrors the Rust ``collect_children_for_wrap``."""
    lifted: list[tuple[int, ...]] = []
    for p in paths:
        try:
            doc.get_element(p)
        except (ValueError, IndexError, KeyError):
            continue
        lifted.append(doc.deletion_target(p))
    sorted_paths = sorted(lifted)
    children = []
    ids: list[str] = []
    resolved: list[tuple[int, ...]] = []
    for p in sorted_paths:
        if any(len(p) >= len(r) and p[:len(r)] == r for r in resolved):
            continue
        try:
            elem = doc.get_element(p)
        except (ValueError, IndexError, KeyError):
            continue
        eid = _element_id(elem)
        if eid is not None:
            ids.append(eid)
        children.append(elem)
        resolved.append(p)
    return children, ids, resolved


def apply_wrap_in_group(model: Model, paths: list[tuple[int, ...]], id: str | None) -> tuple[bool, list[str]]:
    """Wrap the elements at ``paths`` in a new Group, inserted at the TOPMOST
    source's place, in that one's container. Returns ``(changed, targets)``. Mirrors the Rust
    ``apply_wrap_in_group``."""
    from document.keep_place import keep_place_from_moves
    from geometry.element import Group
    doc = model.document
    children, child_ids, sorted_paths = _collect_children_for_wrap(doc, paths)
    if not children:
        return (False, [])
    # Where the topmost stood: each component of its path less the deletions
    # earlier in that same container (as `Controller.group_selection`).
    deleted = {tuple(doc.deletion_target(p)) for p in sorted_paths}
    front = max(deleted)
    if not front:
        return (False, [])
    place = tuple(at - sum(1 for d in deleted if len(d) == k + 1 and d[:k] == front[:k] and d[k] < at)
                  for k, at in enumerate(front))
    insert_parent, insert_index = place[:-1], place[-1]
    new_doc = doc
    deleted_rev: list[tuple[int, ...]] = []
    for p in reversed(sorted_paths):
        if new_doc.get_element_opt(p) is not None:
            actual = new_doc.deletion_target(p)
            new_doc = new_doc.delete_element(p)
            deleted_rev.append(actual)
    group = Group(children=tuple(children), id=id)
    targets = list(child_ids)
    if id is not None:
        targets.append(id)
    if not insert_parent:
        actual_idx = min(insert_index, len(new_doc.layers))
        new_layers = new_doc.layers[:actual_idx] + (group,) + new_doc.layers[actual_idx:]
        import dataclasses
        new_doc = dataclasses.replace(new_doc, layers=new_layers)
        group_path: tuple[int, ...] = (actual_idx,)
    else:
        parent_elem = new_doc.get_element_opt(insert_parent)
        parent_kids = getattr(parent_elem, "children", None)
        actual_idx = min(insert_index, len(parent_kids)) if parent_kids is not None else insert_index
        group_path = insert_parent + (actual_idx,)
        new_doc = _document_insert_element_at(
            new_doc, insert_parent + (insert_index,), group)
    moves = [(old_p, group_path + (j,)) for j, old_p in enumerate(sorted_paths)]
    new_doc = keep_place_from_moves(doc, new_doc, moves)
    remapped, remap = _remap_selection_and_layer(
        doc,
        new_doc,
        PathRemap.wrap_in_group(sorted_paths, insert_parent, actual_idx, deleted_rev=deleted_rev),
    )
    model.edit_document_with_remap(remapped, remap)
    return (True, targets)


def apply_wrap_in_layer(model: Model, paths: list[tuple[int, ...]], name: str, id: str | None) -> tuple[bool, list[str]]:
    """Wrap the elements at ``paths`` in a new top-level Layer with the RESOLVED
    ``name`` literal (always APPENDED). Returns ``(changed, targets)``. Mirrors
    the Rust ``apply_wrap_in_layer``."""
    import dataclasses
    from document.keep_place import keep_place_from_moves
    from geometry.element import Layer
    doc = model.document
    children, child_ids, sorted_paths = _collect_children_for_wrap(doc, paths)
    if not children:
        return (False, [])
    new_doc = doc
    deleted_rev: list[tuple[int, ...]] = []
    for p in reversed(sorted_paths):
        if new_doc.get_element_opt(p) is not None:
            actual = new_doc.deletion_target(p)
            new_doc = new_doc.delete_element(p)
            deleted_rev.append(actual)
    new_layer = Layer(children=tuple(children), name=name, id=id)
    targets = list(child_ids)
    if id is not None:
        targets.append(id)
    new_layer_idx = len(new_doc.layers)
    new_doc = dataclasses.replace(new_doc, layers=new_doc.layers + (new_layer,))
    moves = [(old_p, (new_layer_idx, j)) for j, old_p in enumerate(sorted_paths)]
    new_doc = keep_place_from_moves(doc, new_doc, moves)

    remapped, remap = _remap_selection_and_layer(
        doc,
        new_doc,
        PathRemap.wrap_in_layer(sorted_paths, new_layer_idx, deleted_rev=deleted_rev),
    )
    model.edit_document_with_remap(remapped, remap)
    return (True, targets)


def _panel_row(doc, path: tuple[int, ...]) -> tuple[int, ...]:
    """The row of the Layers panel that ``path`` names. A transformed wrapper is
    one row, whatever it holds, so a path that goes into one names the wrapper.
    Raises when ``path`` names nothing."""
    from geometry.element import TransformedElem
    for n in range(1, len(path)):
        if isinstance(doc.get_element(path[:n]), TransformedElem):
            return path[:n]
    doc.get_element(path)
    return path


def move_refusal(doc, roots: list[tuple[int, ...]], parent: tuple[int, ...]) -> str | None:
    """Why the elements at ``roots`` may not go under ``parent`` (``()`` is the
    top level), or None when they may: the rules of layers.yaml, Drag-and-Drop,
    in its order, the first that fails."""
    from geometry.element import Group, Layer
    if any(parent[:len(r)] == r for r in roots):
        return "into_itself_or_descendant"
    if doc.effective_locked(parent):
        return "locked_parent"
    holder = doc.get_element(parent) if parent else None
    for r in roots:
        layer = isinstance(doc.get_element(r), Layer)
        if not (holder is None or isinstance(holder, Layer) if layer else isinstance(holder, Group)):
            return "wrong_parent_kind"
    return None


def _drop_roots(named) -> list[tuple[int, ...]]:
    """Of the rows ``named``, in document order, those that move by themselves:
    one named beside its own container travels inside it."""
    named = set(named)
    return sorted(p for p in named if not any(p[:n] in named for n in range(1, len(p))))


class DropLanding(NamedTuple):
    """Where dragged rows land: ``move_elements``' ``parent`` and ``index``, the
    part of the row that says so, and the first rule that forbids it, or None."""
    zone: str
    parent: tuple[int, ...]
    index: int
    refused: str | None


def drop_landing(doc, dragged: list[tuple[int, ...]], row: tuple[int, ...], at: float,
                 filtering: bool = False) -> DropLanding | None:
    """Where the rows ``dragged`` land when they are let go over ``row``, ``at``
    of its height from its top (0 to 1), or None when ``row`` names nothing. The
    top quarter of a layer or group is ``before`` it, the bottom quarter
    ``after``, and the middle ``into``, on top of what it holds; any other row
    has an upper and a lower half. The panel draws the top of the drawing first,
    so ``before`` is above in the drawing. ``index`` counts the children that
    are not dragged. ``filtering``: a search or a type filter hides rows. The
    cases are ``algorithms/layers_drop_landing.json``."""
    from geometry.element import Group
    try:
        holds = isinstance(doc.get_element(row), Group)
    except (IndexError, ValueError):
        return None
    edge = 0.25 if holds else 0.5
    zone = "before" if at < edge else "into" if at < 1 - edge else "after"
    parent = row if zone == "into" else row[:-1]
    kids = len(doc.get_element(parent).children if parent else doc.layers)
    below = {"into": kids, "before": row[-1] + 1, "after": row[-1]}[zone]
    index = sum(parent + (i,) not in dragged for i in range(below))
    refused = move_refusal(doc, _drop_roots(dragged), parent)
    return DropLanding(zone, parent, index, refused or ("filter_active" if filtering else None))


def apply_move_elements(model: Model, paths: list[tuple[int, ...]], parent: tuple[int, ...],
                        index: int) -> tuple[bool, list[str]]:
    """Move the elements at ``paths`` under ``parent``, side by side in document
    order: the Layers panel's drop. Every path names a row of the panel in the
    document as it stands before the move. ``index`` counts the children of
    ``parent`` that do not move, 0 at the bottom. An element named beside its
    own container travels inside it. The selection keeps its elements at their
    new paths, except those that have come into a selected container and are
    selected with it. New shapes go into the layer they went into before, or into
    the top-level layer that holds it now. A refused move changes nothing.
    Returns ``(changed, targets)``."""
    import dataclasses
    from document.document import Selection
    doc = model.document
    try:
        roots = _drop_roots(_panel_row(doc, p) for p in paths)
        parent = _panel_row(doc, parent) if parent else ()
    except (IndexError, ValueError):
        return (False, [])
    if move_refusal(doc, roots, parent) is not None:
        return (False, [])
    elems = [doc.get_element(r) for r in roots]
    kids = doc.get_element(parent).children if parent else doc.layers
    if not 0 <= index <= len(kids) - sum(r[:-1] == parent for r in roots):
        return (False, [])

    def left(p):
        """``p`` once the roots are gone."""
        return tuple(i - sum(r[:-1] == p[:k] and r[k] < i for r in roots if len(r) == k + 1)
                     for k, i in enumerate(p))
    at = left(parent)
    k = len(at)

    def moved(p):
        for j, r in enumerate(roots):
            if p[:len(r)] == r:
                return at + (index + j,) + p[len(r):]
        q = left(p)
        beyond = len(q) > k and q[:k] == at and q[k] >= index
        return q[:k] + (q[k] + len(roots),) + q[k + 1:] if beyond else q
    from document.keep_place import keep_place_from_moves
    out = doc
    for r in reversed(roots):
        out = out.delete_element(r)
    moves = []
    for j, e in enumerate(elems):
        landed = at + (index + j,)
        out = _document_insert_element_at(out, landed, e)
        moves.append((roots[j], landed))
    out = keep_place_from_moves(doc, out, moves)
    sel = Selection(dataclasses.replace(es, path=moved(es.path)) for es in doc.selection).outermost()
    layer = moved((doc.selected_layer,))[0] if doc.layers else 0
    model.edit_document_with_remap(
        dataclasses.replace(out, selection=sel, selected_layer=layer),
        PathRemap.move_elements(roots, at, index),
    )
    return (True, [eid for e in elems if (eid := _element_id(e)) is not None])


def apply_unpack_group_at(model: Model, path: tuple[int, ...]) -> tuple[bool, list[str]]:
    """Unpack the Group at ``path``: extract its children, delete the group, and
    re-insert the children at the vacated position (children keep their ids — NO
    minting). A non-Group target (or absent path) is a journal-nothing no-op.
    Returns ``(changed, targets)``. Mirrors the Rust ``apply_unpack_group_at``."""
    from document.keep_place import keep_place_from_moves
    from geometry.element import Group, Layer
    doc = model.document
    try:
        target = doc.get_element(path)
    except (ValueError, IndexError, KeyError):
        return (False, [])
    # Must be a Group (NOT a Layer — Layer is a Group subclass in this app).
    if not isinstance(target, Group) or isinstance(target, Layer):
        return (False, [])
    children = list(target.children)
    targets = [eid for c in children if (eid := _element_id(c)) is not None]
    del_target = doc.deletion_target(path)
    new_doc = doc.delete_element(path)
    insert_path = list(del_target)
    moves = []
    for j, child in enumerate(children):
        landed = tuple(insert_path)
        new_doc = _document_insert_element_at(new_doc, landed, child)
        moves.append((path + (j,), landed))
        insert_path[-1] += 1
    new_doc = keep_place_from_moves(doc, new_doc, moves)
    unpack_remap = PathRemap.unpack_group(path, len(children), del_target)
    remapped, remap = _remap_selection_and_layer(doc, new_doc, unpack_remap)
    model.edit_document_with_remap(remapped, remap)
    return (True, targets)


# ── P6: set_attr_on_selection (OP_LOG.md §9 Phase P6) ───────────────────────
#
# A Model-runner verb applying one attribute to every selected element through a
# Controller mutator. Phase 1 supports the two brush attributes only. The op
# carries the RESOLVED value literal: an empty string clears (None); an unknown
# attr or an absent value key SKIPS. Because the canonical no-op rule
# (commit_txn) is BLIND to stroke_brush (document_to_test_json omits it), a
# stroke_brush-only edit detects an effective change here via layers equality so
# an ineffective set journals nothing. Mirrors the Rust
# ``apply_set_attr_on_selection``.


def apply_set_attr_on_selection(model: Model, attr: str, value: str | None) -> tuple[bool, list[str]]:
    if attr not in ("stroke_brush", "stroke_brush_overrides"):
        return (False, [])
    targets = selection_to_ids(model.document)
    before = model.document.layers
    ctrl = Controller(model=model)
    if attr == "stroke_brush":
        ctrl.set_selection_stroke_brush(value)
    else:
        ctrl.set_selection_stroke_brush_overrides(value)
    changed = model.document.layers != before
    return (changed, targets)


# ── P7: the transform trio (scale / rotate / shear) (OP_LOG.md §9 Phase P7) ──
#
# Each journals the CONFIRM apply by recording one transform op carrying the
# RESOLVED matrix params. The matrix-application CORE composes the SAME
# transform_apply matrix against the selected element paths via the shared
# ``_compose_matrix_over_paths`` (pre-multiply matrix * existing), mirroring the
# production ``_apply_matrix_to_selection`` body exactly. An IDENTITY transform
# is a journal-nothing no-op. ``copy=true`` is handled by the dispatcher
# (journals ``copy_selection`` first). Mirrors the Rust P7 helpers.


def _page_matrix_in_parent(doc, path, matrix):
    """``matrix``, which acts on the PAGE, as it acts in the frame of ``path``'s
    parent: ``P^-1 * matrix * P``, ``P`` the transforms of the groups and layer
    around it. With no transform around it, or one that cannot be undone,
    ``matrix`` itself. Mirrors the Rust ``page_matrix_in_parent``."""
    from document.controller import _accumulated_transform
    around = _accumulated_transform(doc, path, include_own=False)
    inverse = around.inverse() if around is not None else None
    if inverse is None:
        return matrix
    return inverse.multiply(matrix.multiply(around))


def _compose_matrix_over_paths(doc, paths, matrix, stroke_factor, corners):
    """Compose ``matrix`` against every element at ``paths`` (pre-multiply the
    element's existing transform), taken into each element's parent frame first
    (:func:`_page_matrix_in_parent`). When ``stroke_factor`` is set, multiply stroke
    width; when ``corners`` is set, scale rounded-rect rx/ry. Pure (no Model).
    Mirrors the production ``_apply_matrix_to_selection`` + the Rust
    ``compose_matrix_over_paths``."""
    import dataclasses
    from geometry.element import Rect as RectElem, Transform
    new_doc = doc
    for path in paths:
        try:
            elem = new_doc.get_element(path)
        except (ValueError, IndexError, KeyError):
            continue
        current = getattr(elem, "transform", None) or Transform()
        elem = dataclasses.replace(
            elem, transform=_page_matrix_in_parent(doc, path, matrix).multiply(current))
        if stroke_factor is not None:
            elem = _scale_stroke_width(elem, stroke_factor)
        if corners is not None:
            elem = _scale_corners(elem, *corners)
        new_doc = new_doc.replace_element(path, elem)
    return new_doc


def _scale_stroke_width(elem, factor):
    """Multiply ``elem``'s stroke width by ``factor``. A container has no stroke
    of its own: the factor reaches every leaf under it, since the container's
    transform scales them all. Mirrors the Rust ``scale_elem_stroke_width``."""
    import dataclasses
    from geometry.element import Group
    if isinstance(elem, Group):
        return dataclasses.replace(
            elem, children=tuple(_scale_stroke_width(c, factor) for c in elem.children))
    stroke = getattr(elem, "stroke", None)
    if stroke is None:
        return elem
    return dataclasses.replace(elem, stroke=dataclasses.replace(stroke, width=stroke.width * factor))


def _scale_corners(elem, sx_abs, sy_abs):
    """Scale a rounded rect's rx/ry; a container passes the factors to every
    rect under it. Mirrors the Rust ``scale_elem_corners``."""
    import dataclasses
    from geometry.element import Group, Rect as RectElem
    if isinstance(elem, Group):
        return dataclasses.replace(
            elem, children=tuple(_scale_corners(c, sx_abs, sy_abs) for c in elem.children))
    if isinstance(elem, RectElem):
        return dataclasses.replace(elem, rx=elem.rx * sx_abs, ry=elem.ry * sy_abs)
    return elem


def wrap_scale_over_paths_with_remap(doc, paths, matrix, scale_strokes: bool, corners):
    """Like :func:`wrap_scale_over_paths`, also returning the exact
    :class:`PathRemap` for the paths that were actually newly wrapped (in
    execution order) so focus paths track them even when both an ancestor and a
    descendant are selected."""
    from document.document import ElementSelection, Selection
    from geometry.element import Transform, TransformedElem

    targets: list[tuple[int, ...]] = []
    for path in paths:
        p = tuple(path)
        if len(p) == 1:
            layer = doc.get_element_opt(p)
            children = getattr(layer, "children", None) if layer is not None else None
            n = len(children) if children is not None else 0
            targets.extend((p[0], i) for i in range(n))
        else:
            targets.append(p)

    new_doc = doc
    steps: list[PathRemap] = []
    page_matrix = matrix
    for path in targets:
        elem = new_doc.get_element_opt(path)
        if elem is None:
            continue
        matrix = _page_matrix_in_parent(doc, path, page_matrix)
        if (
            isinstance(elem, TransformedElem)
            and elem.scale_strokes == scale_strokes
            # A linked mask scales with the element, so wrap outside both.
            and (elem.mask is None or not elem.mask.linked)
            and (
                elem.transform is None
                or (
                    elem.transform.a == 1.0
                    and elem.transform.b == 0.0
                    and elem.transform.c == 0.0
                    and elem.transform.d == 1.0
                )
            )
        ):
            w = elem.transform if elem.transform is not None else Transform()
            new_matrix = matrix.multiply(w).multiply(elem.matrix)
            child = _scale_corners(elem.child, *corners) if corners is not None else elem.child
            wrapped = dataclasses.replace(
                elem, child=child, matrix=new_matrix, transform=None
            )
        else:
            child = _scale_corners(elem, *corners) if corners is not None else elem
            lifted_id = getattr(child, "id", None)
            if lifted_id is not None:
                child = dataclasses.replace(child, id=None)
            wrapped = TransformedElem(
                child=child, matrix=matrix, scale_strokes=scale_strokes, id=lifted_id
            )
            steps.append(PathRemap.unpack_group(path, 1).inverse())
        new_doc = new_doc.replace_element(path, wrapped)

    target_set = set(targets)
    new_selection = Selection(
        ElementSelection.all(es.path) if es.path in target_set else es
        for es in new_doc.selection
    )
    remap = PathRemap.sequence(steps) if steps else None
    return dataclasses.replace(new_doc, selection=new_selection), remap


def wrap_scale_over_paths(doc, paths, matrix, scale_strokes: bool, corners):
    """Apply a scale by WRAPPING each element at ``paths`` in a
    ``TransformedElem`` wrapper (``matrix``, ``scale_strokes``) instead of
    composing it into a stored transform. Pure (no Model).

    Mirrors Rust's ``wrap_scale_over_paths`` in ``document/op_apply.rs``:
    - A path of length 1 (a layer) stands for each of its children.
    - An existing ``TransformedElem`` with the same ``scale_strokes`` whose
      own ``transform`` is ``None`` or at most a translation
      (``a == 1, b == 0, c == 0, d == 1``) absorbs the scale:
      ``matrix = matrix * own_transform * existing.matrix``,
      ``transform = None``, and ``corners`` applied to its child.
    - Any other target becomes ``TransformedElem(child=<target with corners>,
      matrix=matrix, scale_strokes=scale_strokes)``.
    - Each selection entry naming a target becomes ``ElementSelection.all``.
    """
    new_doc, _ = wrap_scale_over_paths_with_remap(doc, paths, matrix, scale_strokes, corners)
    return new_doc


def corner_compensation(sx: float, sy: float, scale_corners: bool):
    """Under the stored transform the radii already draw x|sx|, x|sy|: Scale
    Corners ON leaves them (None), OFF divides. Mirrors the Rust
    ``corner_compensation``."""
    # A degenerate (zero) factor collapses the shape: nothing to compensate.
    return None if scale_corners or sx == 0 or sy == 0 else (1.0 / abs(sx), 1.0 / abs(sy))


def stroke_compensation(sx: float, sy: float, scale_strokes: bool) -> float | None:
    """The factor the STORED stroke width is multiplied by, so the DRAWN width is
    what SCALE_TOOL.md § Apply behavior says. The scale is stored as a transform,
    which already scales the drawn stroke by sqrt|sx*sy|: Scale Strokes ON leaves
    the width (None), OFF divides it. Mirrors the Rust ``stroke_compensation``."""
    from jas.algorithms.transform_apply import stroke_width_factor
    f = stroke_width_factor(sx, sy)
    # A degenerate (zero) factor collapses the shape: nothing to compensate.
    return None if scale_strokes or f == 0 else 1.0 / f


def _selection_paths(doc) -> list[tuple[int, ...]]:
    """The selection's paths in SELECTION order (D6), as Rust's
    ``selection_paths``; path-sorted until 2026-11-09, when the selection
    was a frozenset."""
    return [es.path for es in doc.selection]


def apply_scale(model: Model, sx: float, sy: float, rx: float, ry: float,
                scale_strokes: bool, scale_corners: bool,
                wrap: bool = False) -> tuple[bool, list[str]]:
    from jas.algorithms.transform_apply import scale_matrix
    if abs(sx - 1.0) < 1e-9 and abs(sy - 1.0) < 1e-9:
        return (False, [])
    targets = selection_to_ids(model.document)
    matrix = scale_matrix(sx, sy, rx, ry)
    stroke_factor = stroke_compensation(sx, sy, scale_strokes)
    corners = corner_compensation(sx, sy, scale_corners)
    paths = _selection_paths(model.document)
    if wrap:
        new_doc, remap = wrap_scale_over_paths_with_remap(
            model.document, paths, matrix, scale_strokes, corners)
        if remap is not None:
            model.edit_document_with_remap(new_doc, remap)
        else:
            model.document = new_doc
    else:
        model.document = _compose_matrix_over_paths(
            model.document, paths, matrix, stroke_factor, corners)
    return (True, targets)


def apply_rotate(model: Model, theta_deg: float, rx: float, ry: float) -> tuple[bool, list[str]]:
    from jas.algorithms.transform_apply import rotate_matrix
    if abs(theta_deg) < 1e-9:
        return (False, [])
    targets = selection_to_ids(model.document)
    matrix = rotate_matrix(theta_deg, rx, ry)
    model.document = _compose_matrix_over_paths(
        model.document, _selection_paths(model.document), matrix, None, None)
    return (True, targets)


def apply_shear(model: Model, angle_deg: float, axis: str, axis_angle_deg: float,
                rx: float, ry: float) -> tuple[bool, list[str]]:
    from jas.algorithms.transform_apply import shear_matrix
    if abs(angle_deg) < 1e-9:
        return (False, [])
    targets = selection_to_ids(model.document)
    matrix = shear_matrix(angle_deg, axis, axis_angle_deg, rx, ry)
    model.document = _compose_matrix_over_paths(
        model.document, _selection_paths(model.document), matrix, None, None)
    return (True, targets)


# ── OP_LOG.md §5 Fork 4 / RECORDED_ELEMENTS.md — the id-primary op family ─────
#
# The id-primary verbs ``select_by_ids`` / ``move_by_ids`` / ``copy_by_ids``
# promote the recorded-recipe vocabulary (input-addressed, side-effect-free) to a
# first-class op family ``op_apply`` can execute, so a captured recipe IS a
# replayable journal segment (RECORDED_ELEMENTS.md §7) and ``capture_recipe``
# collapses to a pass-through. They are ADDITIVE: the selection-relative verbs
# (``select_rect`` / ``move_selection`` / ``copy_selection``) keep their params
# VERBATIM (OP_LOG.md §7 — selection is serialized Document state, so the
# byte-gate reproduces it); this is a NEW family, not a params rewrite. The
# decisive property (OP_LOG.md §7 determinism rule): the operand ids come from the
# OP'S OWN PARAMS, never inferred from ``doc.selection``, so snapshot and replay
# apply identical operands and a recorded recipe survives source edits with NO
# selection dependency.
#
# THE BYTE-GATE RECONCILIATION (OP_LOG.md §6, the gate compares
# document_to_test_json INCLUDING selection): the family is committed as the
# canonical PAIR ``[select_by_ids, <op>_by_ids]``, AND each ``<op>_by_ids`` ALSO
# re-establishes the working selection from its OWN ids before mutating. So the
# replayed selection is byte-identical to ``[select_rect, move_selection]`` for the
# same elements: ``select_by_ids`` resolves ids to paths and writes
# ``ElementSelection.all(path)`` in DOCUMENT ORDER (the same order
# ``_select_flat`` / ``select_rect`` produces), then the mutator routes through the
# SAME shared ``Controller`` body (no divergent second mutation path). Hardened
# reads: an unknown id / a non-array params is SKIPPED, never a panic.


def _id_paths_in_document_order(doc) -> list[tuple[str, tuple[int, ...]]]:
    """Walk the element tree (Group/Layer ``children`` only — the SAME descent
    discipline as the id-index builder ``geometry.live._collect_ref_ids``)
    collecting ``(id, path)`` for every id-bearing element, in DOCUMENT ORDER. The
    id-primary selection builder uses this so a ``select_by_ids`` produces the SAME
    ordered selection a ``select_rect`` over the same elements would — the
    byte-gate reconciliation. Top-level layer ids are NOT resolution targets
    (mirroring the id index), so the walk starts at each layer's children, exactly
    like ``resolver_from_document``. Mirrors the Rust
    ``id_paths_in_document_order``.
    """
    out: list[tuple[str, tuple[int, ...]]] = []

    def walk(elem, path: tuple[int, ...]) -> None:
        eid = _element_id(elem)
        if eid is not None:
            out.append((eid, path))
        children = getattr(elem, "children", None)
        if children is not None:
            for i, child in enumerate(children):
                walk(child, path + (i,))

    for li, layer in enumerate(doc.layers):
        children = getattr(layer, "children", None)
        if children is not None:
            for ci, child in enumerate(children):
                walk(child, (li, ci))
    return out


def _selection_for_ids(doc, ids: list[str]):
    """Build the selection (in DOCUMENT ORDER) for the elements whose ``id`` is in
    ``ids``, as ``ElementSelection.all(path)`` entries. Document order — NOT the
    order of ``ids`` — so the result is byte-identical to what ``select_rect``
    would produce for the same set (the byte-gate reconciliation). An id that
    resolves to no element is silently dropped (hardened: a stale/unknown id is a
    skip), and so is one that is locked, or stands in what is locked: an id
    selects no more than a click does. Mirrors the Rust ``selection_for_ids``.
    """
    from document.document import ElementSelection
    wanted = set(ids)
    return frozenset(
        ElementSelection.all(path)
        for (eid, path) in _id_paths_in_document_order(doc)
        if eid in wanted and not doc.effective_locked(path)
    )


def apply_select_by_ids(model: Model, ctrl: Controller, ids: list[str]) -> list[str]:
    """Resolve ``ids`` to their selection and write it BY PATH (selection-only,
    non-undoable — like ``select_rect``, this goes through the unbracketed
    selection write ``Controller.set_selection``). The id-primary ``select_by_ids``
    body, SHARED by the standalone ``select_by_ids`` op and by ``move_by_ids`` /
    ``copy_by_ids`` (which re-establish the working selection from their own ids
    before the mutation). Returns the resolved selection ids (in document order)
    for ``targets``. Mirrors the Rust ``apply_select_by_ids``.
    """
    ctrl.set_selection(_selection_for_ids(model.document, ids))
    return selection_to_ids(model.document)


# -- PASTE (LAYER_STRUCTURE.md sections 3, 8, 14, 15) --------------------------
# The reference's paste body, mirroring op_apply.rs one function for one:
# `paste_fragment_into` answers WHERE a fragment lands, the clipboard pair
# answers whether there is a fragment at all, and `_paste_run_apply` is the
# only place the run moves. Until 2026-09-22 the reference had no paste body
# in its shared layer, so the four paste families never ran here.

def _parts(elem):
    """``elem`` and every element it is made of: a group's children, a compound
    shape's operands, a transformed element's child. Mirrors Rust
    ``Element::for_each_part``."""
    yield elem
    for c in (*(getattr(elem, "children", None) or ()), *(getattr(elem, "operands", None) or ())):
        yield from _parts(c)
    if getattr(elem, "child", None) is not None:
        yield from _parts(elem.child)


def _originals_named(elems) -> list[str]:
    """The ids the live copies in ``elems`` name, in order (including inside masks)."""
    from geometry.element import ReferenceElem
    return [e.target for top in elems for e in _parts_with_masks(top) if isinstance(e, ReferenceElem)]


def _parts_with_masks(elem):
    """``elem`` and every owned part including ``mask.subtree``."""
    yield elem
    for c in (*(getattr(elem, "children", None) or ()), *(getattr(elem, "operands", None) or ())):
        yield from _parts_with_masks(c)
    if getattr(elem, "child", None) is not None:
        yield from _parts_with_masks(elem.child)
    mask = getattr(elem, "mask", None)
    if mask is not None:
        yield from _parts_with_masks(mask.subtree)


def _renamed(elem, names: dict[str, str]):
    """``elem`` with every id, and every live copy's original, that ``names``
    holds put to its new one (descending into mask subtrees as well)."""
    from geometry.element import ReferenceElem
    change = {}
    if getattr(elem, "id", None) in names:
        change["id"] = names[elem.id]
    if isinstance(elem, ReferenceElem) and elem.target in names:
        change["target"] = names[elem.target]
    for field in ("children", "operands"):
        if getattr(elem, field, None):
            change[field] = tuple(_renamed(c, names) for c in getattr(elem, field))
    if getattr(elem, "child", None) is not None:
        change["child"] = _renamed(elem.child, names)
    mask = getattr(elem, "mask", None)
    if mask is not None:
        change["mask"] = dataclasses.replace(mask, subtree=_renamed(mask.subtree, names))
    return dataclasses.replace(elem, **change) if change else elem


def _settle_names(doc, drawing):
    """A pasted ``drawing`` fitted to ``doc`` (SYMBOLS.md section 7, Copy and
    paste): its layers, and the originals the document has to be given with
    them, every id in both free in the document. Mirrors Rust
    ``settle_names``."""
    from document.controller import element_ids
    here = element_ids(doc)
    # The payload's pages say which document it was copied from.
    ours = bool({a.id for a in doc.artboards} & {a.id for a in drawing.artboards})

    def find_with_masks(d, target_id: str):
        sorted_syms = sorted(d.symbols, key=lambda s: getattr(s, "id", None) or "")
        for top in (*sorted_syms, *d.layers):
            for e in _parts_with_masks(top):
                if getattr(e, "id", None) == target_id:
                    return e
        return None

    def is_the_documents(name: str) -> bool:
        """Whether ``name`` draws the same here as in the drawing, down to
        every original it draws in turn."""
        seen, waiting = set(), [name]
        while waiting:
            n = waiting.pop()
            if n in seen:
                continue
            seen.add(n)
            theirs = find_with_masks(drawing, n)
            if theirs != find_with_masks(doc, n):
                return False
            if theirs is not None:
                waiting += _originals_named([theirs])
        return True

    held = {e.id for layer in drawing.layers for e in _parts_with_masks(layer) if getattr(e, "id", None) is not None}
    brought, seen, waiting = set(), set(held), _originals_named(drawing.layers)
    while waiting:
        name = waiting.pop()
        if name in seen:
            continue
        seen.add(name)
        if name in here and (ours or is_the_documents(name)):
            continue
        for i, original in enumerate(drawing.symbols):
            if i not in brought and any(getattr(e, "id", None) == name for e in _parts_with_masks(original)):
                brought.add(i)
                waiting += _originals_named([original])
    pasted = [*drawing.layers, *(drawing.symbols[i] for i in sorted(brought))]
    taken = here | element_ids(drawing)
    names: dict[str, str] = {}
    last: dict[str, int] = {}
    for elem in (e for top in pasted for e in _parts_with_masks(top)):
        old = getattr(elem, "id", None)
        if old in here and old not in names:
            m = re.fullmatch(r"(.+)-([0-9]{1,6})", old, re.DOTALL)
            base, n = (m[1], int(m[2])) if m else (old, 1)
            n = max(n, last.get(base, 1)) + 1
            while f"{base}-{n}" in taken:
                n += 1
            last[base] = n
            names[old] = f"{base}-{n}"
    if names:
        pasted = [_renamed(e, names) for e in pasted]
    return pasted[:len(drawing.layers)], tuple(pasted[len(drawing.layers):])


def _paste_drawing_into(doc, svg: str, offset: float, preserve_layers: bool):
    """The pasted document for a drawing's markup, or None when nothing lands.
    Ill-formed XML is refused cleanly via ``try_svg_to_document`` rather than
    allocating a fallback empty layer. Mirrors Rust ``paste_drawing_into``."""
    from geometry.svg import try_svg_to_document
    drawing = try_svg_to_document(svg)
    if drawing is None:
        return None
    layers, originals = _settle_names(doc, drawing)
    new_doc = paste_fragment_into(doc, layers, offset, preserve_layers)
    if new_doc is None or not originals:
        return new_doc
    return dataclasses.replace(new_doc, symbols=new_doc.symbols + originals)


def _split_fragment_entry(entry, drawn=()):
    """A fragment's top-level entry as ``(layer name or None, children)``. A
    Layer contributes its non-empty name and its children; anything else is an
    unnamed entry of one. What a layer WEARS (transform, opacity, blend, mask)
    is how its children look, so they arrive in one group that wears it; its
    lock is not worn. So does a layer a live copy draws (its id in ``drawn``),
    which has to stay one thing. Mirrors Rust ``split_fragment_entry``."""
    from geometry.element import BlendMode, Group, Layer, Transform
    if isinstance(entry, Layer):
        wears = (entry.transform not in (None, Transform()) or entry.opacity != 1.0
                 or entry.blend_mode != BlendMode.NORMAL or entry.mask is not None
                 or entry.isolated_blending or entry.knockout_group or entry.id in drawn)
        if wears and entry.children:
            worn = {f.name: getattr(entry, f.name) for f in dataclasses.fields(Group) if f.init}
            return (entry.name or None, [Group(**{**worn, "locked": False, "name": entry.name or None})])
        return (entry.name or None, list(entry.children))
    return (None, [entry])


def _active_paste_target(doc) -> int | None:
    """R2's target, the ACTIVE layer, or None when there is none or it is
    locked (section 15: the artist chose it, so a locked one REFUSES). Mirrors
    Rust ``active_paste_target``."""
    if not doc.layers or doc.active_layer_locked():
        return None
    return min(doc.selected_layer, len(doc.layers) - 1)


def _preserving_layer_target(new_doc, name: str):
    """R3's target for a fragment layer named ``name``, matched against the
    WORKING document so two fragment layers of one name collapse into one
    target. A locked match DIVERTS to a suffixed sibling ('Sky 2', 'Sky 3',
    ...), because the fragment chose it; a missing one is created at the end;
    HIDDEN IS NOT LOCKED. Returns ``(new_doc, index)``. Mirrors Rust
    ``preserving_layer_target``."""
    from geometry.element import Layer
    candidate, n = name, 1
    while True:
        found = next((i for i, layer in enumerate(new_doc.layers)
                      if isinstance(layer, Layer) and layer.name == candidate),
                     None)
        if found is None:
            new_doc = dataclasses.replace(
                new_doc, layers=new_doc.layers + (Layer(name=candidate, children=()),))
            return new_doc, len(new_doc.layers) - 1
        if not new_doc.effective_locked((found,)):
            return new_doc, found
        n += 1
        candidate = f"{name} {n}"


def paste_fragment_into(doc, fragment, offset: float, preserve_layers: bool):
    """The pasted document, or None when nothing lands. Plain Paste (R2)
    flattens every entry into the ACTIVE layer, and a locked active layer
    refuses the WHOLE paste (the working copy is discarded, including any
    sibling an earlier entry created). Preserving Paste (R3) lands a NAMED
    fragment layer in the layer it names. Every pasted element is translated
    by ``offset`` and selected whole. Its ids are taken as they are: a drawing
    comes here through :func:`_settle_names`. Mirrors Rust
    ``paste_fragment_into``."""
    from document.document import ElementSelection
    from document.together import moves_of, settle_copies
    from geometry.element import translate_element
    if not doc.layers:
        return None
    active = _active_paste_target(doc)
    new_doc = doc
    new_selection: list = []
    drawn = set(_originals_named(fragment))
    entries = [_split_fragment_entry(entry, drawn) for entry in fragment]
    # A live copy pasted with its original stays as far from it.
    moves = moves_of([(c, (offset, offset)) for _, children in entries for c in children])
    for name, children in entries:
        if not children:
            continue
        if preserve_layers and name is not None:
            new_doc, idx = _preserving_layer_target(new_doc, name)
        elif active is None:
            return None
        else:
            idx = active
        for child in children:
            layer = new_doc.layers[idx]
            at = len(layer.children)
            layer = dataclasses.replace(
                layer, children=layer.children + (settle_copies(translate_element(child, offset, offset), moves),))
            new_doc = dataclasses.replace(
                new_doc, layers=new_doc.layers[:idx] + (layer,) + new_doc.layers[idx + 1:])
            new_selection.append(ElementSelection.all((idx, at)))
    if not new_selection:
        return None
    # A payload stands on the page: what the layer it lands in wears is taken out.
    from document.keep_place import keep_place
    new_doc = keep_place(new_doc, {es.path: [] for es in new_selection})
    from geometry.element import ReferenceElem, Transform
    layers = list(new_doc.layers)
    for (at, i) in (es.path for es in new_selection):
        kids = list(layers[at].children)
        if _is_a_rest_of_rounding(kids[i].transform, layers[at].transform):
            # A live copy whose original stays behind always gets one.
            is_copy = isinstance(kids[i], ReferenceElem)
            kids[i] = dataclasses.replace(kids[i], transform=Transform() if is_copy else None)
            layers[at] = dataclasses.replace(layers[at], children=tuple(kids))
    return dataclasses.replace(new_doc, layers=tuple(layers), selection=frozenset(new_selection))


def _is_a_rest_of_rounding(t, worn) -> bool:
    """Whether ``t`` is only what is left when a place that the clipboard wrote
    with four decimals is taken out of the layer's exact one, ``worn``: too
    little to see on the page, and what was cut had no transform. Mirrors Rust
    ``is_a_rest_of_rounding``."""
    if t is None or (t.a, t.b, t.c, t.d, t.e, t.f) == (1, 0, 0, 1, 0, 0):
        return False
    a, b, c, d = (worn.a, worn.b, worn.c, worn.d) if worn is not None else (1, 0, 0, 1)
    return (all(abs(x) <= 1e-9 for x in (t.a - 1, t.b, t.c, t.d - 1))
            and all(abs(x) <= 1e-4 for x in (a * t.e + c * t.f, b * t.e + d * t.f)))


def _paste_run_offset(doc, payload: str, base: float) -> float:
    """The effective offset: the Nth consecutive paste of one payload travels
    ``N * base``. ``base == 0`` is paste-in-place, ruled to apply no offset and
    to stay OUTSIDE the run. Mirrors Rust ``Model::paste_run_offset``."""
    if base == 0.0:
        return 0.0
    return base * (_paste_run_count_for(doc, payload) + 1)


def _paste_run_count_for(doc, payload: str) -> int:
    """How many consecutive offset pastes of ``payload`` have landed: 0 when
    the run is empty or counting something else, which is the reset rule --
    the run is keyed to WHAT is pasted."""
    run = doc.paste_run
    return run[1] if run is not None and run[0] == payload else 0


def _paste_run_apply(model: Model, payload: str, base: float, body) -> bool:
    """Apply a paste under the run and advance the run if it landed; the ONLY
    place the run moves. A paste that lands nothing neither writes nor
    advances. The advanced run is written in the SAME Document as the paste,
    so one undo step takes both back. Mirrors Rust ``paste_run_apply``."""
    doc = model.document
    new_doc = body(doc, _paste_run_offset(doc, payload, base))
    if new_doc is None:
        return False
    if base != 0.0:
        new_doc = dataclasses.replace(
            new_doc, paste_run=(payload, _paste_run_count_for(doc, payload) + 1))
    model.edit_document(new_doc)
    return True


def apply_paste(model: Model, svg: str, offset: float, preserve_layers: bool) -> bool:
    """``paste_fragment_into`` against a Model, under the run, from the
    fragment MARKUP (what the run is keyed to). Mirrors Rust ``apply_paste``."""
    return _paste_run_apply(
        model, svg, offset, lambda doc, eff: _paste_drawing_into(doc, svg, eff, preserve_layers))


#: What a program may write before the root: an instruction, a comment, or a
#: DOCTYPE, whose internal subset and quoted values may hold any ``>``.
_BEFORE_THE_ROOT = re.compile(
    r"""[ \t\r\n]*(?:<\?.*?\?>|<!--.*?-->|<!(?!--)(?:"[^"]*"|'[^']*'|<!--(?:(?!-->).)*-->"""
    r"""|\[(?:"[^"]*"|'[^']*'|<!--(?:(?!-->).)*-->|[^\]"'<]|<(?!!--))*\]|[^>\["'<]|<(?!!--))*>)""",
    re.DOTALL)


def clipboard_text_is_svg(text: str) -> bool:
    """A test of how the payload BEGINS (its first element), never a parse
    attempt: markup copied from a browser is text the artist wants as text.
    Mirrors Rust ``clipboard_text_is_svg``."""
    if text.strip().startswith("<?xml"):
        return True
    rest = text.removeprefix("\ufeff")
    while before := _BEFORE_THE_ROOT.match(rest):
        rest = rest[before.end():]
    tag = re.match(r"[ \t\r\n]*<([^ \t\r\n/>]+)[ \t\r\n/>]", rest)
    if tag is None:
        return False
    prefix, colon, local = tag[1].partition(":")
    if not colon:
        return prefix == "svg"
    from geometry.svg import _is_xml_name_char, _is_xml_name_start
    return (local == "svg" and prefix != "" and _is_xml_name_start(ord(prefix[0]))
            and all(_is_xml_name_char(ord(c)) for c in prefix))


def normalize_text_line_breaks(text: str) -> str:
    """Replace soft returns and non-LF line ends (U+000B, U+000C, U+0085,
    U+2028, U+2029, CRLF, CR) with U+000A so pasted text breaks lines and
    survives XML 1.0 serialization. Mirrors Rust ``normalize_text_line_breaks``
    and Swift ``normalizeTextLineBreaks``."""
    if not any(ch in text for ch in ("\r", "\x0b", "\x0c", "\x85", "\u2028", "\u2029")):
        return text
    out: list[str] = []
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        if ch == "\r":
            out.append("\n")
            if i + 1 < n and text[i + 1] == "\n":
                i += 2
            else:
                i += 1
        elif ch in ("\x0b", "\x0c", "\x85", "\u2028", "\u2029"):
            out.append("\n")
            i += 1
        else:
            out.append(ch)
            i += 1
    return "".join(out)


def _paste_text_element_into(doc, text: str, offset: float):
    """A non-SVG payload as a Text element in the ACTIVE layer at ``(offset,
    offset + 3.2)``, its first baseline one 16pt line below the place, with a
    black fill and every other field at its default. A locked active layer
    refuses (section 15). Mirrors Rust
    ``paste_text_element_into``."""
    from document.document import ElementSelection
    from geometry.element import Fill, RgbColor, Text
    active = _active_paste_target(doc)
    if active is None:
        return None
    layer = doc.layers[active]
    at = len(layer.children)
    layer = dataclasses.replace(
        layer, children=layer.children + (
            Text(x=offset, y=offset + 3.2, content=normalize_text_line_breaks(text),
                 fill=Fill(color=RgbColor(0.0, 0.0, 0.0))),))
    from document.keep_place import keep_place
    new_doc = dataclasses.replace(
        doc, layers=doc.layers[:active] + (layer,) + doc.layers[active + 1:],
        selection=frozenset({ElementSelection.all((active, at))}))
    return keep_place(new_doc, {(active, at): []})


def paste_refused_notice_params(text) -> dict | None:
    """Row 862: when clipboard text announces itself as SVG yet is not
    well-formed XML, return the parameters of
    ``workspace/dialogs/open_refused_notice.yaml``; otherwise ``None``.
    Well-formed SVG (including an empty ``<svg/>``), plain text, empty and
    unreadable clipboards stay silent. Mirrors Rust
    ``paste_refused_notice_params`` and Swift ``pasteRefusedNoticeParams``."""
    if not isinstance(text, str) or not text or not clipboard_text_is_svg(text):
        return None
    from geometry.svg import try_svg_to_document
    return {"from_clipboard": True} if try_svg_to_document(text) is None else None


def paste_clipboard_text_into(doc, text, offset: float, preserve_layers: bool):
    """D4/D5: an unreadable (None) or empty clipboard is a no-op; SVG markup
    takes the fragment path; anything else is pasted as text, where
    ``preserve_layers`` has nothing to bite on. Mirrors Rust
    ``paste_clipboard_text_into``."""
    if not text:
        return None
    if clipboard_text_is_svg(text):
        return _paste_drawing_into(doc, text, offset, preserve_layers)
    return _paste_text_element_into(doc, text, offset)


def apply_paste_clipboard_text(model: Model, text, offset: float,
                               preserve_layers: bool) -> bool:
    """The production payload dispatch under the run. Mirrors Rust
    ``apply_paste_clipboard_text``."""
    if text is None:
        return False
    return _paste_run_apply(
        model, text, offset,
        lambda doc, eff: paste_clipboard_text_into(doc, text, eff, preserve_layers))


# The SELECTION-ONLY verbs: they change ``doc.selection`` and nothing else, so
# they are non-undoable and must stay journal-neutral (no transaction is opened
# for them). Named ONCE so a new selection verb has one place to register.
# Mirrors Rust ``is_selection_only_verb`` and JasSwift ``isSelectionOnlyVerb``.
_SELECTION_ONLY_VERBS = frozenset({
    "select_rect", "select_by_ids", "select_element", "select_path", "select_all",
    "add_to_selection", "set_target_layer",
})


def op_apply(model: Model, op: dict) -> None:
    """The single op dispatcher (OP_LOG.md §4). Applies one primitive op to the
    model and records it into the open transaction (the ``checkpoint_equivalence``
    gate, §5-6). History-navigation ops (``snapshot``/``undo``/``redo``) manage
    the transaction boundary / journal cursor and are NOT primitive ops, so they
    early-return WITHOUT being journaled. ``record_op`` is a no-op when no
    transaction is open, so this is safe to call unconditionally.
    """
    if not isinstance(op, dict):
        return
    name = op.get("op")
    if not isinstance(name, str):
        # A primitive op with no verb is malformed; skip it (never raise).
        return

    # History-navigation ops (OP_LOG.md §5): they manage transaction boundaries
    # / the journal cursor and are NOT primitive ops, so they are never
    # journaled. ``snapshot`` commits the prior action's transaction (relocated
    # redo-clear) and opens a new one, so the mutator ops that follow JOIN one
    # checkpoint; undo/redo end the open context and move the cursor.
    if name == "snapshot":
        model.commit_txn()
        model.begin_txn()
        return
    if name == "undo":
        model.undo()
        return
    if name == "redo":
        model.redo()
        return

    # OP_LOG.md §9 (Increment 3b-B) — close the subsequent-drag-frame journaling
    # hole. Every verb below except ``select_rect`` is an UNDOABLE mutation; in
    # this app the Controller methods mutate via ``replace()`` with NO txn
    # bracket and never self-bracket. On a bare drag frame (selection.yaml emits
    # ``doc.snapshot`` only on the FIRST mousemove), there is no self-commit to
    # close the txn early as there is in the self-bracketing apps, so the op
    # would simply never be recorded (no open transaction). Opening the
    # transaction HERE — and leaving it OPEN — makes ``record_op`` land the op,
    # and the batch owner (run_effects) names + commits the single transaction.
    # ``begin_txn`` is a no-op while one is already open, so the harness (which
    # always brackets around ``op_apply``) and the snapshot-led first frame are
    # byte-unchanged. ``select_rect`` is EXCLUDED: it only changes selection
    # (non-undoable, serialized state), so a bare marquee must stay
    # journal-neutral — opening a txn for it would spuriously journal a
    # selection-only batch as an undoable step. ``select_by_ids`` is the id-primary
    # twin (selection-only, non-undoable), so it is excluded for the identical
    # reason.
    if name not in _SELECTION_ONLY_VERBS and not model.in_txn:
        model.begin_txn()

    ctrl = Controller(model=model)

    # Fork-4 ``targets`` (OP_LOG.md §9). Populated for the THREE replay-safe
    # verbs ``capture_recipe`` consumes; every other verb keeps it empty.
    # ``move_selection``/``copy_selection`` resolve the source ids BEFORE the
    # mutation (a copy is born id-less; a move can change which ids are selected
    # — pre-mutation avoids the post-mutation-id hazard). ``select_rect``
    # resolves AFTER its Controller call (the selection it just established IS
    # the keystone targets).
    targets: list[str] = []
    if name in ("move_selection", "copy_selection"):
        targets = selection_to_ids(model.document)

    # ── id-primary op family (OP_LOG.md §5 Fork 4 / RECORDED_ELEMENTS.md) ──
    # Operand ids come from the OP'S OWN PARAMS (never doc.selection), so snapshot
    # and replay apply identical operands (the §7 determinism rule). Each
    # ``*_by_ids`` re-establishes the working selection from its own ids (via the
    # SHARED ``apply_select_by_ids`` body) BEFORE routing through the SAME
    # ``Controller`` mutator the selection-relative verb uses, so the replayed
    # document+selection is byte-identical to ``[select_rect, move_selection]``
    # (the byte-gate reconciliation, OP_LOG.md §6).
    if name == "select_by_ids":
        # Selection-only / non-undoable (like select_rect): write the resolved
        # selection BY PATH in document order; targets = the resolved ids (the
        # keystone the recipe seeds its working set from).
        targets = apply_select_by_ids(model, ctrl, str_list_field(op, "ids"))
    elif name == "move_by_ids":
        # Set the working selection from the OP's ids, then run the SAME mutator
        # ``move_selection`` uses. targets = the operand ids (from params, resolved
        # to the selection) — never inferred post-mutation.
        targets = apply_select_by_ids(model, ctrl, str_list_field(op, "ids"))
        ctrl.move_selection(num_field(op, "dx"), num_field(op, "dy"))
    elif name == "copy_by_ids":
        # Resolve the source selection directly without an intermediate
        # unbracketed selection write so focus/typing state stays aligned until
        # the single remapped copy edit runs.
        from document.document import Selection
        src_sel = Selection.of(_selection_for_ids(model.document, str_list_field(op, "from"))).outermost()
        targets = selection_to_ids(dataclasses.replace(model.document, selection=src_sel))
        ctrl.copy_selection_of(src_sel, num_field(op, "dx"), num_field(op, "dy"))
    elif name == "select_rect":
        # ``root`` (G11): the innermost isolation entry, written by the marquee
        # effect ONLY while isolated, so every op recorded outside isolation
        # carries no key. A present but malformed root skips the op rather than
        # running unscoped (a malformed payload skips the op, as parse_path says).
        root = parse_path(op["root"]) if "root" in op else None
        if "root" in op and root is None:
            return
        ctrl.select_rect(
            num_field(op, "x"),
            num_field(op, "y"),
            num_field(op, "width"),
            num_field(op, "height"),
            extend=bool_field(op, "extend"),
            root=root,
        )
        # Keystone: the resolved selection is this op's targets, so
        # ``capture_recipe`` can seed its working set (empty targets => empty
        # recipe). Resolved AFTER the Controller call.
        targets = selection_to_ids(model.document)
    elif name == "select_element":
        # Selection-only, like select_rect. Mirrors op_apply.rs "select_element"
        # and JasSwift's twin. Until 2026-09-21 the reference had no such verb,
        # so the final ``else`` skipped it SILENTLY: every corpus case that
        # selects by path selected nothing, and whatever followed acted on an
        # empty selection. A path naming no element is skipped here; Rust
        # returns MissingTarget, and the reference has no op-error channel.
        path = parse_path(op.get("path"))
        if not path:
            return
        try:
            model.document.get_element(path)
        except (IndexError, KeyError, TypeError, AttributeError, ValueError):
            return
        ctrl.select_element(path)
        targets = selection_to_ids(model.document)
    elif name == "select_path":
        # The Layers select square's DIRECT selection (STATUS-jas item 38): the
        # selection becomes exactly the element at ``path``, never lifted to a
        # grouped child's group. Mirrors op_apply.rs "select_path". An absent
        # path is skipped, as for select_element (no op-error channel here).
        from document.document import ElementSelection
        path = parse_path(op.get("path"))
        if not path:
            return
        try:
            model.document.get_element(path)
        except (IndexError, KeyError, TypeError, AttributeError, ValueError):
            return
        ctrl.set_selection(frozenset([ElementSelection.all(path)]))
        targets = selection_to_ids(model.document)
    elif name == "set_target_layer":
        # The document's TARGET layer, where a new element lands (STATUS-jas
        # item 38 (iii)): the top-level index of ``path``. Selection-class: no
        # undo step. An empty path or an absent layer is skipped (no op-error
        # channel here). Mirrors op_apply.rs "set_target_layer".
        from dataclasses import replace
        path = parse_path(op.get("path"))
        if not path or path[0] >= len(model.document.layers):
            return
        model.set_document_unbracketed(replace(model.document, selected_layer=path[0]))
    elif name == "select_all":
        # Selection-only. Top-level objects, a group counting as ONE (section
        # 16). Mirrors op_apply.rs "select_all", through the production
        # Controller.select_all, never a copy of its walk.
        ctrl.select_all()
        targets = selection_to_ids(model.document)
    elif name == "add_to_selection":
        # Selection-only. The additive seam shift-click uses: idempotent, and
        # section 16.4 through Controller.add_to_selection. Mirrors
        # op_apply.rs "add_to_selection". A path naming no element is skipped
        # (Rust returns MissingTarget; the reference has no op-error channel).
        path = parse_path(op.get("path"))
        if not path:
            return
        try:
            model.document.get_element(path)
        except (IndexError, KeyError, TypeError, AttributeError):
            return
        ctrl.add_to_selection(path)
        targets = selection_to_ids(model.document)
    elif name == "paste":
        # The `text` param is the RAW CLIPBOARD PAYLOAD (JSON null = the read
        # failed); `svg` is fragment markup that presupposes the SVG branch.
        # Not two paths: SVG text lands in the same paste_fragment_into body.
        # Mirrors op_apply.rs "paste".
        offset = num_field(op, "offset")
        preserve = bool_field(op, "preserve_layers")
        if "text" in op:
            text = op.get("text")
            apply_paste_clipboard_text(
                model, text if isinstance(text, str) else None, offset, preserve)
        else:
            svg = str_field(op, "svg")
            if svg is None:
                return
            apply_paste(model, svg, offset, preserve)
    elif name == "set_character_attribute":
        # TSPAN.md's character-attribute write. Mirrors op_apply.rs
        # "set_character_attribute": a missing path, attribute or value skips
        # (Rust returns MissingParam; the reference has no op-error channel),
        # and a char bound that is absent or not a non-negative integer reads
        # 0, as Rust's `as_u64().unwrap_or(0)` does.
        path = parse_path(op.get("path"))
        attribute = str_field(op, "attribute")
        value = str_field(op, "value")
        if not path or attribute is None or value is None:
            return

        def _u64_or_zero(v):
            ok = isinstance(v, int) and not isinstance(v, bool) and v >= 0
            return v if ok else 0
        ctrl.set_character_attribute(
            path, _u64_or_zero(op.get("char_start")),
            _u64_or_zero(op.get("char_end")), attribute, value)
    elif name == "toggle_element_lock":
        # The Layers-panel lock toggle, through the same pure
        # Document.toggling_element_lock the panel calls. Mirrors op_apply.rs
        # "toggle_element_lock". A path naming no element is skipped (Rust
        # returns MissingTarget; the reference has no op-error channel).
        path = parse_path(op.get("path"))
        if not path:
            return
        try:
            model.document.get_element(path)
        except (IndexError, KeyError, TypeError, AttributeError):
            return
        model.edit_document(model.document.toggling_element_lock(path))
    elif name in ("cycle_element_visibility", "set_element_name"):
        # The Layers row's eye and rename commit (STATUS-jas item 38), through
        # the pure Document helpers. Mirrors op_apply.rs. A path naming no
        # element is skipped, as toggle_element_lock's is.
        path = parse_path(op.get("path"))
        if not path:
            return
        doc = model.document
        if name == "cycle_element_visibility":
            new_doc = doc.cycling_element_visibility(path)
        else:
            new_name = op.get("name")
            new_doc = doc.naming_element(path, new_name if isinstance(new_name, str) else "")
        if new_doc is not doc:
            model.edit_document(new_doc)
    elif name == "set_element_visibility":
        # The Layers solo's write (STATUS-jas item 8): one element's own
        # visibility, by name ("preview" / "outline" / "invisible"). Mirrors
        # op_apply.rs. A path naming no element, or an unknown name, is skipped.
        from geometry.element import Visibility
        path = parse_path(op.get("path"))
        vis = {"preview": Visibility.PREVIEW, "outline": Visibility.OUTLINE,
               "invisible": Visibility.INVISIBLE}.get(op.get("visibility"))
        if not path or vis is None:
            return
        doc = model.document
        new_doc = doc.setting_element_visibility(path, vis)
        if new_doc is not doc:
            model.edit_document(new_doc)
    elif name == "move_selection":
        ctrl.move_selection(num_field(op, "dx"), num_field(op, "dy"))
    elif name == "copy_selection":
        ctrl.copy_selection(num_field(op, "dx"), num_field(op, "dy"))
    elif name == "assign_id":
        path = parse_path(op.get("path"))
        id_ = str_field(op, "id")
        if path is None or id_ is None:
            return
        ctrl.assign_id(path, id_)
    elif name == "create_reference":
        target_path = parse_path(op.get("target_path"))
        target_id = str_field(op, "target_id")
        ref_id = str_field(op, "ref_id")
        if target_path is None or target_id is None or ref_id is None:
            return
        ctrl.create_reference(target_path, target_id, ref_id)
    elif name == "make_symbol":
        path = parse_path(op.get("path"))
        master_id = str_field(op, "master_id")
        ref_id = str_field(op, "ref_id")
        if path is None or master_id is None or ref_id is None:
            return
        ctrl.make_symbol(path, master_id, ref_id)
    elif name == "place_instance":
        master_id = str_field(op, "master_id")
        ref_id = str_field(op, "ref_id")
        if master_id is None or ref_id is None:
            return
        ctrl.place_instance(master_id, ref_id)
    # ── Concept-pack ops (CONCEPTS.md §6-7) ──
    # The two verbs the Concepts panel emits, given journal-replay arms so a
    # placed/edited concept instance survives capture+replay byte-identically
    # (the §7 determinism rule). Both carry every operand VALUE-IN-OP: the
    # concept id, the RESOLVED default params, and the minted elem id (place);
    # the path, param name, and committed value (set). Nothing is re-derived on
    # replay (the registry could have changed), so replay reconstructs the exact
    # Generated instance the live edit produced. A malformed payload SKIPS (never
    # raises, never journals). Mirrors the Rust place_concept_instance /
    # set_concept_param arms.
    elif name == "place_concept_instance":
        concept_id = str_field(op, "concept_id")
        elem_id = str_field(op, "elem_id")
        if concept_id is None or elem_id is None:
            return
        params = op.get("params")
        if not isinstance(params, dict):
            params = {}
        ctrl.place_concept_instance(concept_id, params, elem_id)
    elif name == "set_concept_param":
        path = parse_path(op.get("path"))
        cname = str_field(op, "name")
        if path is None or cname is None:
            return
        ctrl.set_concept_param(path, cname, num_field(op, "value"))
    # Apply a concept operation (CONCEPTS.md §9). ``op_id`` rides as journal
    # metadata only (the semantic verb); ``changes`` is the production-RESOLVED
    # param map (value-in-op) that is actually applied — replay merges it and
    # never re-evaluates the operation's expressions nor consults the registry.
    # Malformed/missing path or changes SKIPS (the controller also no-ops on an
    # empty/non-dict ``changes``, so nothing journals). Mirrors the Rust
    # apply_concept_operation arm.
    elif name == "apply_concept_operation":
        path = parse_path(op.get("path"))
        changes = op.get("changes")
        if path is None or not isinstance(changes, dict):
            return
        ctrl.apply_concept_operation(path, changes)
    # Promote a raw shape to a Generated concept instance (CONCEPTS.md §10 — the
    # fitter / ``promote``). Every operand is value-in-op: the detection ran at
    # production time, so replay just rebuilds the element. The ``transform`` is
    # the 6-element matrix ``[a,b,c,d,e,f]`` (default identity). Malformed/missing
    # path or concept_id SKIPS. Mirrors the Rust promote_to_concept arm.
    elif name == "promote_to_concept":
        path = parse_path(op.get("path"))
        concept_id = str_field(op, "concept_id")
        if path is None or concept_id is None:
            return
        params = op.get("params")
        if not isinstance(params, dict):
            params = {}
        transform = parse_transform(op.get("transform"))
        ctrl.promote_to_concept(path, concept_id, params, transform)
    # The fill/stroke widget's Gradient button (GRADIENT.md §Fill-type
    # coupling): every selected member whose active attribute holds no
    # gradient takes its own solid colour's seed. Selection-relative: the seed
    # is a function of the document the op applies to, so replay rebuilds it.
    # A non-bool ``fill_on_top`` SKIPS. Mirrors the Rust promote_to_gradient arm.
    elif name == "promote_to_gradient":
        fill_on_top = op.get("fill_on_top")
        if not isinstance(fill_on_top, bool):
            return
        ctrl.promote_selection_to_gradient(fill_on_top)
    # The fill/stroke widget's Color button (GRADIENT.md §Demotion to solid):
    # every selected member whose active attribute holds a gradient takes its
    # first stop as the solid. Selection-relative, as promote_to_gradient. A
    # non-bool ``fill_on_top`` SKIPS. Mirrors the Rust demote_to_solid arm.
    elif name == "demote_to_solid":
        fill_on_top = op.get("fill_on_top")
        if not isinstance(fill_on_top, bool):
            return
        ctrl.demote_selection_to_solid(fill_on_top)
    elif name == "set_selection_fill":
        from geometry.element import Color, Fill
        if "color" not in op:
            return
        raw_color = op.get("color")
        if raw_color is None:
            ctrl.set_selection_fill(None)
        elif isinstance(raw_color, str):
            c = Color.from_hex(raw_color.strip())
            if c is None:
                return
            raw_op = op.get("opacity")
            if isinstance(raw_op, (int, float)) and not isinstance(raw_op, bool):
                ctrl.set_selection_fill(Fill(c, max(0.0, min(1.0, float(raw_op)))))
            else:
                ctrl.map_selection_fill(
                    lambda f: Fill(c, f.opacity if f is not None else 1.0))
    elif name == "edit_selection_color" and op.get("edit") == "swap":
        ctrl.swap_selection_paint()
    elif name == "swap_selection_arrowheads":
        ctrl.swap_selection_arrowheads()
    elif name == "edit_selection_color":
        edit = str_field(op, "edit")
        fill_on_top = op.get("fill_on_top")
        if edit is None or not isinstance(fill_on_top, bool):
            return
        raw_op = op.get("opacity")
        opacity = (float(raw_op)
                   if isinstance(raw_op, (int, float)) and not isinstance(raw_op, bool)
                   else None)
        ctrl.edit_selection_color(edit, fill_on_top, opacity)
    elif name == "detach":
        path = parse_path(op.get("path"))
        if path is None:
            return
        ctrl.detach(path)
    elif name == "redefine":
        master_id = str_field(op, "master_id")
        path = parse_path(op.get("path"))
        ref_id = str_field(op, "ref_id")
        if master_id is None or path is None or ref_id is None:
            return
        ctrl.redefine(master_id, path, ref_id)
    elif name == "duplicate_symbol":
        master_id, new_id = str_field(op, "master_id"), str_field(op, "new_id")
        if master_id is None or new_id is None:
            return
        ctrl.duplicate_symbol(master_id, new_id, str_field(op, "name"))
    elif name == "delete_symbol":
        master_id = str_field(op, "master_id")
        if master_id is None:
            return
        ctrl.delete_symbol(master_id)
    elif name == "set_instance_transform":
        from geometry.element import Transform
        path = parse_path(op.get("path"))
        t = op.get("transform")
        if path is None or not isinstance(t, dict):
            return
        ctrl.set_instance_transform(
            path,
            Transform(
                a=num_field(t, "a"), b=num_field(t, "b"),
                c=num_field(t, "c"), d=num_field(t, "d"),
                e=num_field(t, "e"), f=num_field(t, "f"),
            ),
        )
    elif name == "delete_at":
        # P4 structural tree-mutation. A missing/malformed path or an absent
        # element early-returns BEFORE record_op (a no-op journals nothing).
        path = parse_path(op.get("path"))
        if path is None:
            return
        changed, t = apply_delete_element_at(model, path)
        if not changed:
            return
        targets = t
    elif name == "delete_selection":
        # P4: the document's serialized selection IS the operand. An empty
        # selection is a no-op that journals nothing.
        changed, t = apply_delete_selection(model)
        if not changed:
            return
        targets = t
    elif name == "insert_after":
        # P4 value-in-op: the op carries the WHOLE element as serde JSON.
        path = parse_path(op.get("path"))
        element = parse_element(op)
        if path is None or element is None:
            return
        targets = apply_insert_element_after(model, path, element)
    elif name == "insert_at":
        parent_path = parse_path(op.get("parent_path"))
        element = parse_element(op)
        if parent_path is None or element is None:
            return
        idx_v = op.get("index")
        index = int(idx_v) if isinstance(idx_v, (int, float)) and not isinstance(idx_v, bool) else 0
        targets = insert_element_at(model, parent_path, index, element)
    elif name == "wrap_in_group":
        # P5 multi-step replayed as one op; optional value-in-op id.
        paths = parse_path_list(op.get("paths"))
        if paths is None or not paths:
            return
        changed, t = apply_wrap_in_group(model, paths, str_field(op, "id"))
        if not changed:
            return
        targets = t
    elif name == "move_elements":
        # The Layers panel's drop. A missing list, parent or index is skipped
        # (the apps name what is missing; no op-error channel here).
        paths, parent, index = parse_path_list(op.get("paths")), parse_path(op.get("parent")), op.get("index")
        if not paths or parent is None or not isinstance(index, int) or isinstance(index, bool):
            return
        changed, t = apply_move_elements(model, paths, parent, index)
        if not changed:
            return
        targets = t
    elif name == "wrap_in_layer":
        # P5: the name is a RESOLVED literal (replay never re-derives it).
        paths = parse_path_list(op.get("paths"))
        if paths is None or not paths:
            return
        name_lit = str_field(op, "name") or ""
        changed, t = apply_wrap_in_layer(model, paths, name_lit, str_field(op, "id"))
        if not changed:
            return
        targets = t
    elif name == "unpack_group_at":
        path = parse_path(op.get("path"))
        if path is None:
            return
        changed, t = apply_unpack_group_at(model, path)
        if not changed:
            return
        targets = t
    elif name == "set_attr_on_selection":
        # P6: a missing value key is a hard skip (no silent clear). When
        # present, an empty string clears (None); a non-empty string sets.
        attr = str_field(op, "attr")
        if attr is None:
            return
        if "value" not in op:
            return
        value_field = op.get("value")
        value = value_field if isinstance(value_field, str) and value_field != "" else None
        changed, t = apply_set_attr_on_selection(model, attr, value)
        if not changed:
            return
        targets = t
    elif name == "scale_transform":
        # P7: RESOLVED matrix params; identity is a journal-nothing no-op.
        scale_strokes = op["scale_strokes"] if isinstance(op.get("scale_strokes"), bool) else True
        scale_corners = op["scale_corners"] if isinstance(op.get("scale_corners"), bool) else False
        wrap = op["wrap"] if isinstance(op.get("wrap"), bool) else False
        changed, t = apply_scale(
            model, num_field(op, "sx"), num_field(op, "sy"),
            num_field(op, "rx"), num_field(op, "ry"),
            scale_strokes, scale_corners, wrap)
        if not changed:
            return
        targets = t
    elif name == "rotate_transform":
        changed, t = apply_rotate(
            model, num_field(op, "angle"), num_field(op, "rx"), num_field(op, "ry"))
        if not changed:
            return
        targets = t
    elif name == "shear_transform":
        # Default to "horizontal" only when `axis` is None (absent, or not a
        # string), matching Rust's `str_field(op, "axis").unwrap_or("horizontal")`
        # and Swift's `strField(op, "axis") ?? "horizontal"`; a present `""`
        # stays `""` so `shear_matrix` treats it as the identity.
        axis = str_field(op, "axis")
        if axis is None:
            axis = "horizontal"
        changed, t = apply_shear(
            model, num_field(op, "angle"), axis, num_field(op, "axis_angle"),
            num_field(op, "rx"), num_field(op, "ry"))
        if not changed:
            return
        targets = t
    elif name in _PRINT_CONFIG_VERBS:
        # P1: print-config field setters. A type-mismatch/unknown-field skip
        # mutates nothing AND records nothing (early-return before record_op).
        field = str_field(op, "field")
        if field is None or "value" not in op:
            return
        idx_v = op.get("index")
        index = int(idx_v) if isinstance(idx_v, (int, float)) and not isinstance(idx_v, bool) else 0
        if not apply_print_config_field(model, name, field, op.get("value"), index):
            return
    elif name == "set_artboard_field":
        # P2: each carries RESOLVED literals; a skip journals nothing.
        ab_id = str_field(op, "id")
        field = str_field(op, "field")
        if ab_id is None or field is None or "value" not in op:
            return
        if not apply_set_artboard_field(model, ab_id, field, op.get("value")):
            return
        targets = [ab_id]
    elif name == "set_artboard_options_field":
        field = str_field(op, "field")
        if field is None or "value" not in op:
            return
        if not apply_set_artboard_options_field(model, field, op.get("value")):
            return
    elif name == "delete_artboard_by_id":
        ab_id = str_field(op, "id")
        if ab_id is None:
            return
        if not apply_delete_artboard_by_id(model, ab_id):
            return
        targets = [ab_id]
    elif name == "move_artboards_up":
        ids = str_list_field(op, "ids")
        if not apply_move_artboards(model, ids, down=False):
            return
        targets = ids
    elif name == "move_artboards_down":
        ids = str_list_field(op, "ids")
        if not apply_move_artboards(model, ids, down=True):
            return
        targets = ids
    elif name == "move_artboards_to":
        # The Artboards panel's drop. A missing index is skipped.
        ids, index = str_list_field(op, "ids"), op.get("index")
        if not isinstance(index, int) or isinstance(index, bool) or not apply_move_artboards_to(model, ids, index):
            return
        targets = ids
    elif name == "rearrange_artboards":
        # The OK of the dialog Rearrange All Artboards. A bad field is skipped.
        from document.artboard_artwork import rearranged, with_artboards_moved
        def number(key, least):
            v = op.get(key)
            return v if isinstance(v, (int, float)) and not isinstance(v, bool) and v >= least else None
        columns, spacing, direction = number("columns", 1), number("spacing", 0), op.get("direction", "ltr")
        if columns is None or columns != int(columns) or spacing is None or direction not in ("ltr", "rtl"):
            return
        boards = model.document.artboards
        places = rearranged(boards, op.get("layout"), int(columns), direction == "rtl", spacing)
        if places is None:
            return
        way = lambda a, b: 0.0 if abs(b - a) < 1e-9 else b - a
        by = {a.id: (way(a.x, x), way(a.y, y)) for a, (x, y) in zip(boards, places)}
        if all(d == (0.0, 0.0) for d in by.values()):
            return
        targets = [a.id for a in boards]
        model.document = with_artboards_moved(model.document, by, op.get("artwork") is not False)
    elif name == "create_artboard":
        # P3 VALUE-IN-OP: read the already-minted id VERBATIM (never mint).
        ab_id = str_field(op, "id")
        if not ab_id:
            return
        apply_create_artboard(model, ab_id, op.get("fields"))
        targets = [ab_id]
    elif name == "duplicate_artboard":
        source_id = str_field(op, "id")
        new_id = str_field(op, "new_id")
        if not source_id or not new_id:
            return
        name_lit = str_field(op, "name") or ""
        if not apply_duplicate_artboard(
                model, source_id, new_id, name_lit,
                num_field(op, "offset_x"), num_field(op, "offset_y"),
                op.get("artwork") or ()):
            return
        targets = [new_id]
    elif name == "lock_selection":
        ctrl.lock_selection()
    elif name == "unlock_all":
        ctrl.unlock_all()
    elif name == "hide_selection":
        ctrl.hide_selection()
    elif name == "show_all":
        ctrl.show_all()
    elif name == "group_selection":
        ctrl.group_selection()
    elif name == "ungroup_selection":
        ctrl.ungroup_selection()
    elif name == "ungroup_all":
        ctrl.ungroup_all()
    elif name == "boolean_union":
        from panels.boolean_apply import apply_destructive_boolean
        apply_destructive_boolean(model, "union")
    elif name == "simplify":
        precision = op.get("precision")
        precision = float(precision) if isinstance(precision, (int, float)) else 0.5
        ctrl.simplify_selection(precision)
    else:
        # Unknown verb: a malformed/unsupported production payload is skipped
        # rather than raising. NOTE: this used to say the corpus "only carries
        # known verbs, so this never fires under test". It fired: the ports
        # added `select_element` after the five-port-parity tag and the corpus
        # used it, and this branch swallowed it without a sound until
        # scripts/check_reference_drift.py ran the harness at HEAD.
        return

    # Capture the op into the open transaction so the journal replays to the same
    # document — the checkpoint_equivalence gate (OP_LOG.md §5-6). ``targets``
    # (Fork 4) is populated above for the three replay-safe verbs; empty for
    # every other verb. ``record_op`` is a no-op when no transaction is open.
    model.record_op(PrimitiveOp(op=name, params=dict(op), targets=targets))
