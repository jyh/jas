"""Canonical Test JSON serialization for cross-language equivalence testing.

See CROSS_LANGUAGE_TESTING.md at the repository root for the full
specification.  Every semantic document value has exactly one JSON
string representation, so byte-for-byte comparison of the output is a
valid equivalence check.
"""

import json
import math

from document.document import (
    Document, ElementSelection, Selection, SortedCps,
    _SelectionAll, _SelectionPartial,
)
from geometry.element import (
    Element, Line, Rect, Circle, Ellipse, Polyline, Polygon,
    Path, Text, TextPath, Group, Layer, normalize_layer_color,
    Color, RgbColor, HsbColor, CmykColor,
    Fill, Stroke, Transform, Visibility,
    LineCap, LineJoin, Arrowhead, ArrowAlign,
    MoveTo, LineTo as LineToCmd, CurveTo, SmoothCurveTo,
    QuadTo, SmoothQuadTo, ArcTo, ClosePath,
    CompoundOperation, CompoundShape, RecordedElem, ReferenceElem,
    GeneratedElem, LiveElement, TransformedElem,
    BlendMode, FillRule, Gradient, GradientMethod, GradientNode, GradientStop,
    GradientType, Mask, SpreadMethod, StrokeAlign, StrokeSubMode, StrokeWidthPoint, gradient_place,
)
from geometry.normalize import dedupe_element_ids

# ------------------------------------------------------------------ #
# Float formatting                                                    #
# ------------------------------------------------------------------ #

def _fmt(v: float) -> str:
    # SIX decimals (R3), as in both active ports since 2026-08-02. At 4dp the
    # oracle shared the SVG writer's position quantizer, so a divergence below
    # 1e-4 was invisible by construction. Six and not more: see the rationale
    # beside `fmt` in jas_dioxus/src/geometry/test_json.rs.
    # Round half away from zero to match Rust `f64::round()` and Swift
    # `Double.rounded()`, and add `+ 0.0` so values rounding to zero never
    # print `-0.0`.
    rounded = math.copysign(math.floor(abs(v) * 1000000 + 0.5), v) / 1000000 + 0.0
    if rounded == math.trunc(rounded) and rounded % 1 == 0:
        return f"{rounded:.1f}"
    s = f"{rounded:.6f}"
    # Strip trailing zeros but keep at least one digit after decimal.
    while s.endswith("0") and not s.endswith(".0"):
        s = s[:-1]
    return s

# ------------------------------------------------------------------ #
# JSON building helpers                                               #
# ------------------------------------------------------------------ #

def _json_string(v: str) -> str:
    """A JSON string, a line end in it escaped too. Mirrors Rust
    ``json_escape_string``."""
    return json.dumps(v, ensure_ascii=False)


class _JsonObj:
    def __init__(self):
        self._entries: list[tuple[str, str]] = []

    def str(self, key: str, v: str):
        self._entries.append((key, _json_string(v)))

    def num(self, key: str, v: float):
        self._entries.append((key, _fmt(v)))

    def int_(self, key: str, v: int):
        self._entries.append((key, str(v)))

    def bool_(self, key: str, v: bool):
        self._entries.append((key, "true" if v else "false"))

    def null(self, key: str):
        self._entries.append((key, "null"))

    def empty_as_null(self, key: str, v: str):
        """Emit an empty string as null, otherwise as a JSON string.
        Matches the canonical-JSON rule that default / omitted
        attributes render as null.
        """
        if v == "":
            self.null(key)
        else:
            self.str(key, v)

    def raw(self, key: str, json: str):
        self._entries.append((key, json))

    def build(self) -> str:
        self._entries.sort(key=lambda e: e[0])
        pairs = [f'"{k}":{v}' for k, v in self._entries]
        return "{" + ",".join(pairs) + "}"


def _json_array(items: list[str]) -> str:
    return "[" + ",".join(items) + "]"


def _canonical_value(v) -> str:
    """Canonical JSON of an arbitrary JSON-ish value (sorted object keys,
    fixed floats via ``_fmt``), so a recorded element's recipe ``params``
    serialize byte-identically (RECORDED_ELEMENTS.md §8 / OP_LOG.md §5
    canonicalization). Mirrors the Rust ``canonical_value``."""
    if v is None:
        return "null"
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, (int, float)):
        return _fmt(float(v))
    if isinstance(v, str):
        return _json_string(v)
    if isinstance(v, (list, tuple)):
        return _json_array([_canonical_value(x) for x in v])
    if isinstance(v, dict):
        keys = sorted(v.keys())
        entries = [f'{_canonical_value(k)}:{_canonical_value(v[k])}'
                   for k in keys]
        return "{" + ",".join(entries) + "}"
    raise ValueError(f"Uncanonicalizable value: {v!r}")


# ------------------------------------------------------------------ #
# Type serializers                                                    #
# ------------------------------------------------------------------ #

def _color_json(c: Color) -> str:
    o = _JsonObj()
    if isinstance(c, RgbColor):
        o.num("a", c.a)
        o.num("b", c.b)
        o.num("g", c.g)
        o.num("r", c.r)
        o.str("space", "rgb")
    elif isinstance(c, HsbColor):
        o.num("a", c.a)
        o.num("b", c.b)
        o.num("h", c.h)
        o.num("s", c.s)
        o.str("space", "hsb")
    elif isinstance(c, CmykColor):
        o.num("a", c.a)
        o.num("c", c.c)
        o.num("k", c.k)
        o.num("m", c.m)
        o.str("space", "cmyk")
        o.num("y", c.y)
    return o.build()


def ops_json(ops) -> str:
    """A recorded element's recipe, in the one spelling every port writes."""
    return _json_array([
        f'{{"op":{_json_string(op.op)},"params":{_canonical_value(op.params)},'
        f'"targets":{_json_array([_json_string(t) for t in op.targets])}}}' for op in ops])


def parse_ops(v) -> tuple:
    """The inverse of :func:`ops_json`."""
    from document.op_log import PrimitiveOp
    return tuple(PrimitiveOp(op=o.get("op", ""), params=dict(o.get("params") or {}), targets=list(o.get("targets") or []))
                 for o in v or ())


def _fill_json(fill: Fill | None) -> str:
    if fill is None:
        return "null"
    o = _JsonObj()
    o.raw("color", _color_json(fill.color))
    o.num("opacity", fill.opacity)
    return o.build()


def _stroke_json(stroke: Stroke | None) -> str:
    if stroke is None:
        return "null"
    o = _JsonObj()
    o.raw("color", _color_json(stroke.color))
    o.str("linecap", stroke.linecap.value)
    o.str("linejoin", stroke.linejoin.value)
    o.num("opacity", stroke.opacity)
    o.num("width", stroke.width)
    # The four stroke fields this codec dropped by construction until the
    # reference caught up with the ports' CODECSEE wave (see
    # `_extended_element_fields`). Emitted only when non-default, per this
    # file's identity-omission convention, so a stroke that carries none of
    # them serializes byte-identically to before. Mirrors the Rust
    # `stroke_json` key for key.
    if stroke.align != StrokeAlign.CENTER:
        o.str("align", stroke.align.value)
    if stroke.dash_pattern:
        o.raw("dash_pattern", _json_array([_fmt(x) for x in stroke.dash_pattern]))
    if stroke.dash_offset != 0.0 and math.isfinite(stroke.dash_offset):
        o.num("dash_offset", stroke.dash_offset)
    if stroke.dash_align_anchors:
        o.bool_("dash_align_anchors", True)
    if stroke.miter_limit != 10.0:
        o.num("miter_limit", stroke.miter_limit)
    # The five arrowhead fields, under the same convention (the ports'
    # codec_field_survival test_json column closed 2026-10-17). Mirrors the
    # Rust `stroke_json` key for key.
    if stroke.start_arrow != Arrowhead.NONE:
        o.str("start_arrow", stroke.start_arrow.value)
    if stroke.end_arrow != Arrowhead.NONE:
        o.str("end_arrow", stroke.end_arrow.value)
    if stroke.start_arrow_scale != 100.0:
        o.num("start_arrow_scale", stroke.start_arrow_scale)
    if stroke.end_arrow_scale != 100.0:
        o.num("end_arrow_scale", stroke.end_arrow_scale)
    if stroke.arrow_align != ArrowAlign.TIP_AT_END:
        o.str("arrow_align", stroke.arrow_align.value)
    return o.build()


def gradient_json(g: Gradient) -> str:
    """A gradient, in the ONE form every implementation can write
    byte-identically. A stop's colour is written as this file's colour
    OBJECT, not the hex string this model stores: jas_dioxus stores a
    `Color`, so hex is the narrower form. As in JasSwift, the reader
    converts the object back to hex, so a shared fixture can only carry a
    stop colour a hex string can express."""
    o = _JsonObj()
    o.num("angle", g.angle)
    o.num("aspect_ratio", g.aspect_ratio)
    o.bool_("dither", g.dither)
    o.str("method", g.method.value)
    nodes = []
    for n in g.nodes:
        n_o = _JsonObj()
        n_o.raw("color", _color_json(_hex_color(n.color)))
        n_o.num("opacity", n.opacity)
        n_o.num("spread", n.spread)
        n_o.num("x", n.x)
        n_o.num("y", n.y)
        nodes.append(n_o.build())
    o.raw("nodes", _json_array(nodes))
    stops = []
    for st in g.stops:
        s_o = _JsonObj()
        s_o.raw("color", _color_json(_hex_color(st.color)))
        s_o.num("location", st.location)
        s_o.num("midpoint_to_next", st.midpoint_to_next)
        s_o.num("opacity", st.opacity)
        stops.append(s_o.build())
    o.raw("stops", _json_array(stops))
    for key, value in g.placed():
        o.num(key, value)
    if g.spread_method != SpreadMethod.PAD:
        o.str("spread_method", g.spread_method.value)
    o.str("stroke_sub_mode", g.stroke_sub_mode.value)
    o.str("type", g.type.value)
    return o.build()


def _hex_color(s: str) -> Color:
    # JasSwift's fallback for an unparseable stop colour: opaque black.
    return Color.from_hex(s) or RgbColor(r=0.0, g=0.0, b=0.0, a=1.0)


def _mask_json(m: Mask) -> str:
    """An opacity mask. The subtree is a FULL nested element, so the mask's
    own artwork carries everything an element carries, recursively."""
    o = _JsonObj()
    o.bool_("clip", m.clip)
    o.bool_("disabled", m.disabled)
    o.bool_("invert", m.invert)
    o.bool_("linked", m.linked)
    o.raw("subtree", _element_json(m.subtree))
    o.raw("unlink_transform", _transform_json(m.unlink_transform))
    return o.build()


def _width_points_json(pts) -> str:
    items = []
    for p in pts:
        o = _JsonObj()
        o.num("t", p.t)
        o.num("width_left", p.width_left)
        o.num("width_right", p.width_right)
        items.append(o.build())
    return _json_array(items)


def _transform_json(t: Transform | None) -> str:
    if t is None:
        return "null"
    o = _JsonObj()
    o.num("a", t.a)
    o.num("b", t.b)
    o.num("c", t.c)
    o.num("d", t.d)
    o.num("e", t.e)
    o.num("f", t.f)
    return o.build()


def _visibility_str(v: Visibility) -> str:
    return {
        Visibility.INVISIBLE: "invisible",
        Visibility.OUTLINE: "outline",
        Visibility.PREVIEW: "preview",
    }[v]


def _common_fields(o: _JsonObj, elem: Element):
    o.bool_("locked", elem.locked)
    # After Layer.name → common-name merge, every element (Layer
    # included) reads its name from common.name (Group.name is the
    # parent definition; Layer inherits it).
    n = getattr(elem, "name", None)
    if n is None:
        o.null("name")
    else:
        o.str("name", n)
    # Stable id is additive: emit only when set, so id-less elements
    # serialize byte-identically to before (keys are sorted on output).
    eid = getattr(elem, "id", None)
    if eid is not None:
        o.str("id", eid)
    o.num("opacity", elem.opacity)
    o.raw("transform", _transform_json(elem.transform))
    o.str("visibility", _visibility_str(elem.visibility))


def _text_decoration_array_json(td: str) -> str:
    """Emit ``text_decoration`` as a sorted JSON array of CSS tokens.
    Empty string or ``"none"`` produces ``[]``. Matches Rust's
    canonical form."""
    tokens = sorted({t for t in td.split() if t and t != "none"})
    return _json_array([_json_string(t) for t in tokens])


_PARAGRAPH_KEYS = (
    "jas_role",
    "jas_list_style",
    "text_align",
    "text_align_last",
    "jas_single_word_justify",
    "jas_hyphenate",
    "jas_hanging_punctuation",
    "jas_hyphenate_capitalized",
    "jas_left_indent",
    "jas_right_indent",
    "text_indent",
    "jas_space_before",
    "jas_space_after",
    "jas_word_spacing_min",
    "jas_word_spacing_desired",
    "jas_word_spacing_max",
    "jas_letter_spacing_min",
    "jas_letter_spacing_desired",
    "jas_letter_spacing_max",
    "jas_glyph_scaling_min",
    "jas_glyph_scaling_desired",
    "jas_glyph_scaling_max",
    "jas_auto_leading",
    "jas_hyphenate_min_word",
    "jas_hyphenate_min_before",
    "jas_hyphenate_min_after",
    "jas_hyphenate_limit",
    "jas_hyphenate_zone",
    "jas_hyphenate_bias",
)


def _default_tspan_json(content: str) -> str:
    """Emit a single default tspan carrying ``content`` — id 0 and
    every override ``null``. Used to derive the canonical ``tspans``
    array from the flat ``content`` string on emit."""
    o = _JsonObj()
    o.null("baseline_shift")
    o.str("content", content)
    o.null("dx")
    o.null("font_family")
    o.null("font_size")
    o.null("font_style")
    o.null("font_variant")
    o.null("font_weight")
    o._entries.append(("id", "0"))
    o.null("jas_aa_mode")
    o.null("jas_fractional_widths")
    o.null("jas_kerning_mode")
    o.null("jas_no_break")
    o.null("letter_spacing")
    o.null("line_height")
    o.null("rotate")
    o.null("style_name")
    o.null("text_decoration")
    o.null("text_rendering")
    o.null("text_transform")
    o.null("transform")
    o.null("xml_lang")
    # The paragraph attributes, null like every override above.
    for key in _PARAGRAPH_KEYS:
        o.null(key)
    return o.build()


def _tspan_fill_json(fill) -> str:
    if fill is None:
        return "null"
    if fill == "none":
        return '"none"'
    return _fill_json(fill)


def _tspan_stroke_json(stroke) -> str:
    if stroke is None:
        return "null"
    if stroke == "none":
        return '"none"'
    return _stroke_json(stroke)


def _tspan_json(t) -> str:
    """Emit a full Tspan as a canonical JSON object. Override fields
    that are ``None`` serialize as ``null``. ``text_decoration`` is
    a sorted array of CSS tokens when present."""
    o = _JsonObj()
    o._entries.append(("baseline_shift",
        _null_or_num(t.baseline_shift)))
    o.str("content", t.content)
    o._entries.append(("dx", _null_or_num(t.dx)))
    # Per-tspan fill is additive: emitted only when set ("none" or a Fill
    # object), so every golden written before the field existed stays
    # byte-identical. Mirrors Rust `test_json.rs`.
    if t.fill is not None:
        o.raw("fill", _tspan_fill_json(t.fill))
    if t.stroke is not None:
        o.raw("stroke", _tspan_stroke_json(t.stroke))
    o._entries.append(("font_family", _null_or_str(t.font_family)))
    o._entries.append(("font_size", _null_or_num(t.font_size)))
    o._entries.append(("font_style", _null_or_str(t.font_style)))
    o._entries.append(("font_variant", _null_or_str(t.font_variant)))
    o._entries.append(("font_weight", _null_or_str(t.font_weight)))
    o._entries.append(("id", str(int(t.id))))
    o._entries.append(("jas_aa_mode", _null_or_str(t.jas_aa_mode)))
    o._entries.append(("jas_fractional_widths", _null_or_bool(t.jas_fractional_widths)))
    o._entries.append(("jas_kerning_mode", _null_or_str(t.jas_kerning_mode)))
    o._entries.append(("jas_no_break", _null_or_bool(t.jas_no_break)))
    o._entries.append(("letter_spacing", _null_or_num(t.letter_spacing)))
    o._entries.append(("line_height", _null_or_num(t.line_height)))
    o._entries.append(("rotate", _null_or_num(t.rotate)))
    o._entries.append(("style_name", _null_or_str(t.style_name)))
    if t.text_decoration is None:
        o.null("text_decoration")
    else:
        members = sorted(t.text_decoration)
        o._entries.append(("text_decoration",
            _json_array([_json_string(m) for m in members])))
    o._entries.append(("text_rendering", _null_or_str(t.text_rendering)))
    o._entries.append(("text_transform", _null_or_str(t.text_transform)))
    o.null("transform")  # transform on tspan omitted for now
    o._entries.append(("xml_lang", _null_or_str(t.xml_lang)))
    # The paragraph attributes (the paragraph wrapper tspan carries them),
    # null when absent like every key above. `build` sorts the keys.
    o._entries.append(("jas_role", _null_or_str(t.jas_role)))
    o._entries.append(("jas_list_style", _null_or_str(t.jas_list_style)))
    o._entries.append(("text_align", _null_or_str(t.text_align)))
    o._entries.append(("text_align_last", _null_or_str(t.text_align_last)))
    o._entries.append(("jas_single_word_justify", _null_or_str(t.jas_single_word_justify)))
    o._entries.append(("jas_hyphenate", _null_or_bool(t.jas_hyphenate)))
    o._entries.append(("jas_hanging_punctuation", _null_or_bool(t.jas_hanging_punctuation)))
    o._entries.append(("jas_hyphenate_capitalized", _null_or_bool(t.jas_hyphenate_capitalized)))
    o._entries.append(("jas_left_indent", _null_or_num(t.jas_left_indent)))
    o._entries.append(("jas_right_indent", _null_or_num(t.jas_right_indent)))
    o._entries.append(("text_indent", _null_or_num(t.text_indent)))
    o._entries.append(("jas_space_before", _null_or_num(t.jas_space_before)))
    o._entries.append(("jas_space_after", _null_or_num(t.jas_space_after)))
    o._entries.append(("jas_word_spacing_min", _null_or_num(t.jas_word_spacing_min)))
    o._entries.append(("jas_word_spacing_desired", _null_or_num(t.jas_word_spacing_desired)))
    o._entries.append(("jas_word_spacing_max", _null_or_num(t.jas_word_spacing_max)))
    o._entries.append(("jas_letter_spacing_min", _null_or_num(t.jas_letter_spacing_min)))
    o._entries.append(("jas_letter_spacing_desired", _null_or_num(t.jas_letter_spacing_desired)))
    o._entries.append(("jas_letter_spacing_max", _null_or_num(t.jas_letter_spacing_max)))
    o._entries.append(("jas_glyph_scaling_min", _null_or_num(t.jas_glyph_scaling_min)))
    o._entries.append(("jas_glyph_scaling_desired", _null_or_num(t.jas_glyph_scaling_desired)))
    o._entries.append(("jas_glyph_scaling_max", _null_or_num(t.jas_glyph_scaling_max)))
    o._entries.append(("jas_auto_leading", _null_or_num(t.jas_auto_leading)))
    o._entries.append(("jas_hyphenate_min_word", _null_or_num(t.jas_hyphenate_min_word)))
    o._entries.append(("jas_hyphenate_min_before", _null_or_num(t.jas_hyphenate_min_before)))
    o._entries.append(("jas_hyphenate_min_after", _null_or_num(t.jas_hyphenate_min_after)))
    o._entries.append(("jas_hyphenate_limit", _null_or_num(t.jas_hyphenate_limit)))
    o._entries.append(("jas_hyphenate_zone", _null_or_num(t.jas_hyphenate_zone)))
    o._entries.append(("jas_hyphenate_bias", _null_or_num(t.jas_hyphenate_bias)))
    return o.build()


def _null_or_num(v):
    return "null" if v is None else _fmt(v)


def _null_or_str(v):
    return "null" if v is None else _json_string(v)


def _null_or_bool(v):
    return "null" if v is None else ("true" if v else "false")


def _path_command_json(cmd) -> str:
    o = _JsonObj()
    if isinstance(cmd, MoveTo):
        o.str("cmd", "M")
        o.num("x", cmd.x)
        o.num("y", cmd.y)
    elif isinstance(cmd, LineToCmd):
        o.str("cmd", "L")
        o.num("x", cmd.x)
        o.num("y", cmd.y)
    elif isinstance(cmd, CurveTo):
        o.str("cmd", "C")
        o.num("x", cmd.x)
        o.num("x1", cmd.x1)
        o.num("x2", cmd.x2)
        o.num("y", cmd.y)
        o.num("y1", cmd.y1)
        o.num("y2", cmd.y2)
    elif isinstance(cmd, SmoothCurveTo):
        o.str("cmd", "S")
        o.num("x", cmd.x)
        o.num("x2", cmd.x2)
        o.num("y", cmd.y)
        o.num("y2", cmd.y2)
    elif isinstance(cmd, QuadTo):
        o.str("cmd", "Q")
        o.num("x", cmd.x)
        o.num("x1", cmd.x1)
        o.num("y", cmd.y)
        o.num("y1", cmd.y1)
    elif isinstance(cmd, SmoothQuadTo):
        o.str("cmd", "T")
        o.num("x", cmd.x)
        o.num("y", cmd.y)
    elif isinstance(cmd, ArcTo):
        o.str("cmd", "A")
        o.bool_("large_arc", cmd.large_arc)
        o.num("rx", cmd.rx)
        o.num("ry", cmd.ry)
        o.bool_("sweep", cmd.sweep)
        o.num("x", cmd.x)
        o.num("x_rotation", cmd.x_rotation)
        o.num("y", cmd.y)
    elif isinstance(cmd, ClosePath):
        o.str("cmd", "Z")
    return o.build()


def _points_json(points) -> str:
    items = [f"[{_fmt(x)},{_fmt(y)}]" for x, y in points]
    return _json_array(items)


# ------------------------------------------------------------------ #
# Element serializer                                                  #
# ------------------------------------------------------------------ #

def _extended_element_fields(o: _JsonObj, elem: Element):
    """The TWELVE fields this codec dropped by construction, emitted for
    every element kind that can hold them. Mirrors the Rust
    `extended_element_fields` and the JasSwift `extendedElementFields`.

    WHY. Every document-level gate snapshots this codec, including THE
    PRESERVATION LAW's (transcripts/EDIT_SEMANTICS_FREEZE.md 4.1/4.2,
    "serialize before, serialize after, diff"). A field the codec does not
    emit is a field that law cannot range over. The ports closed this on
    2026-07-28 (CODECSEE); the reference did not, and the `test_json` column
    of test_fixtures/expected/codec_field_survival.json is where
    `test_codec_field_survival` measures it.

    Every key is emitted only when non-default, so an element carrying none
    of them serializes byte-identically to before, and a destroyed field
    loses its key, which is part of the diff. A field this model does not
    hold on a kind is never written for it: `tool_origin` lives on Path
    alone here, as in JasSwift.
    """
    mode = getattr(elem, "blend_mode", BlendMode.NORMAL)
    if mode != BlendMode.NORMAL:
        o.str("mode", mode.value)
    mask = getattr(elem, "mask", None)
    if mask is not None:
        o.raw("mask", _mask_json(mask))
    tool_origin = getattr(elem, "tool_origin", None)
    if tool_origin is not None:
        o.str("tool_origin", tool_origin)
    fill_gradient = getattr(elem, "fill_gradient", None)
    if fill_gradient is not None:
        o.raw("fill_gradient", gradient_json(fill_gradient))
    stroke_gradient = getattr(elem, "stroke_gradient", None)
    if stroke_gradient is not None:
        o.raw("stroke_gradient", gradient_json(stroke_gradient))
    width_points = getattr(elem, "width_points", ())
    if width_points:
        o.raw("width_points", _width_points_json(width_points))
    if isinstance(elem, Path):
        if elem.stroke_brush is not None:
            o.str("stroke_brush", elem.stroke_brush)
        if elem.stroke_brush_overrides is not None:
            o.str("stroke_brush_overrides", elem.stroke_brush_overrides)
    # The two CONTAINER-only flags (Group, and Layer by inheritance), only
    # when true, which keeps every shipped golden byte-identical.
    if isinstance(elem, Group):
        if elem.isolated_blending:
            o.bool_("isolated_blending", True)
        if elem.knockout_group:
            o.bool_("knockout_group", True)
    # A layer's own colour (row 53(b)), only when it has one, which keeps
    # every shipped golden byte-identical.
    if isinstance(elem, Layer) and elem.color is not None:
        o.str("color", elem.color)
    if isinstance(elem, Layer) and not elem.prints:
        o.bool_("print", False)
    # The paint a live element holds itself, only when set. A Transformed
    # wrapper has none: it answers with its child's.
    if isinstance(elem, LiveElement) and not isinstance(elem, TransformedElem):
        if elem.fill is not None:
            o.raw("fill", _fill_json(elem.fill))
        if elem.stroke is not None:
            o.raw("stroke", _stroke_json(elem.stroke))


def _element_json(elem: Element) -> str:
    o = _JsonObj()
    if isinstance(elem, Layer):
        # Layer must be checked before Group since Layer extends Group.
        o.str("type", "layer")
        # After Layer.name → common-name merge, _common_fields emits
        # name uniformly (no separate Layer "name" emit needed).
        _common_fields(o, elem)
        children = [_element_json(c) for c in elem.children]
        o.raw("children", _json_array(children))
    elif isinstance(elem, Group):
        o.str("type", "group")
        _common_fields(o, elem)
        children = [_element_json(c) for c in elem.children]
        o.raw("children", _json_array(children))
    elif isinstance(elem, Line):
        o.str("type", "line")
        _common_fields(o, elem)
        o.raw("stroke", _stroke_json(elem.stroke))
        o.num("x1", elem.x1)
        o.num("x2", elem.x2)
        o.num("y1", elem.y1)
        o.num("y2", elem.y2)
    elif isinstance(elem, Rect):
        o.str("type", "rect")
        _common_fields(o, elem)
        o.raw("fill", _fill_json(elem.fill))
        o.num("height", elem.height)
        o.num("rx", elem.rx)
        o.num("ry", elem.ry)
        o.raw("stroke", _stroke_json(elem.stroke))
        o.num("width", elem.width)
        o.num("x", elem.x)
        o.num("y", elem.y)
    elif isinstance(elem, Circle):
        o.str("type", "circle")
        _common_fields(o, elem)
        o.num("cx", elem.cx)
        o.num("cy", elem.cy)
        o.raw("fill", _fill_json(elem.fill))
        o.num("r", elem.r)
        o.raw("stroke", _stroke_json(elem.stroke))
    elif isinstance(elem, Ellipse):
        o.str("type", "ellipse")
        _common_fields(o, elem)
        o.num("cx", elem.cx)
        o.num("cy", elem.cy)
        o.raw("fill", _fill_json(elem.fill))
        o.num("rx", elem.rx)
        o.num("ry", elem.ry)
        o.raw("stroke", _stroke_json(elem.stroke))
    elif isinstance(elem, Polyline):
        o.str("type", "polyline")
        _common_fields(o, elem)
        o.raw("fill", _fill_json(elem.fill))
        o.raw("points", _points_json(elem.points))
        o.raw("stroke", _stroke_json(elem.stroke))
    elif isinstance(elem, Polygon):
        o.str("type", "polygon")
        _common_fields(o, elem)
        o.raw("fill", _fill_json(elem.fill))
        o.raw("points", _points_json(elem.points))
        o.raw("stroke", _stroke_json(elem.stroke))
    elif isinstance(elem, Path):
        o.str("type", "path")
        _common_fields(o, elem)
        cmds = [_path_command_json(c) for c in elem.d]
        o.raw("d", _json_array(cmds))
        o.raw("fill", _fill_json(elem.fill))
        # The carried rule is part of what a path MEANS; emitted only when
        # it is not the nonzero default (identity omission), so existing
        # goldens are unchanged. Mirrors the Rust `Element::Path` arm.
        if elem.fill_rule is FillRule.EVENODD:
            o.str("fill_rule", "evenodd")
        o.raw("stroke", _stroke_json(elem.stroke))
    elif isinstance(elem, Text):
        o.str("type", "text")
        _common_fields(o, elem)
        # Extended element-wide attribute slots. Still-null slots are
        # placeholders until Text grows per-element override fields
        # (see TSPAN.md Attribute Home).
        o.empty_as_null("baseline_shift", elem.baseline_shift)
        o.null("dx")
        o.raw("fill", _fill_json(elem.fill))
        o.str("font_family", elem.font_family)
        o.num("font_size", elem.font_size)
        o.str("font_style", elem.font_style)
        o.empty_as_null("font_variant", elem.font_variant)
        o.str("font_weight", elem.font_weight)
        o.num("height", elem.height)
        o.empty_as_null("horizontal_scale", elem.horizontal_scale)
        o.empty_as_null("jas_aa_mode", elem.aa_mode)
        o.null("jas_fractional_widths")
        o.empty_as_null("jas_kerning_mode", elem.kerning)
        o.null("jas_no_break")
        o.empty_as_null("letter_spacing", elem.letter_spacing)
        o.empty_as_null("line_height", elem.line_height)
        o.empty_as_null("rotate", elem.rotate)
        o.raw("stroke", _stroke_json(elem.stroke))
        o.null("style_name")
        # Point-text anchor: emitted ONLY when set, so every golden written
        # before the field existed is byte-identical. Mirrors Rust `test_json.rs`.
        if elem.text_anchor:
            o.str("text_anchor", elem.text_anchor)
        o.raw("text_decoration", _text_decoration_array_json(elem.text_decoration))
        o.null("text_rendering")
        o.empty_as_null("text_transform", elem.text_transform)
        o.raw("tspans", _json_array([_tspan_json(t) for t in elem.tspans]))
        o.empty_as_null("vertical_scale", elem.vertical_scale)
        o.num("width", elem.width)
        o.num("x", elem.x)
        o.empty_as_null("xml_lang", elem.xml_lang)
        o.num("y", elem.y)
    elif isinstance(elem, TextPath):
        o.str("type", "text_path")
        _common_fields(o, elem)
        o.empty_as_null("baseline_shift", elem.baseline_shift)
        cmds = [_path_command_json(c) for c in elem.d]
        o.raw("d", _json_array(cmds))
        o.null("dx")
        o.raw("fill", _fill_json(elem.fill))
        o.str("font_family", elem.font_family)
        o.num("font_size", elem.font_size)
        o.str("font_style", elem.font_style)
        o.empty_as_null("font_variant", elem.font_variant)
        o.str("font_weight", elem.font_weight)
        o.empty_as_null("horizontal_scale", elem.horizontal_scale)
        o.empty_as_null("jas_aa_mode", elem.aa_mode)
        o.null("jas_fractional_widths")
        o.empty_as_null("jas_kerning_mode", elem.kerning)
        o.null("jas_no_break")
        o.empty_as_null("letter_spacing", elem.letter_spacing)
        o.empty_as_null("line_height", elem.line_height)
        o.empty_as_null("rotate", elem.rotate)
        o.num("start_offset", elem.start_offset)
        o.raw("stroke", _stroke_json(elem.stroke))
        o.null("style_name")
        if elem.text_anchor:
            o.str("text_anchor", elem.text_anchor)
        o.raw("text_decoration", _text_decoration_array_json(elem.text_decoration))
        o.null("text_rendering")
        o.empty_as_null("text_transform", elem.text_transform)
        o.raw("tspans", _json_array([_tspan_json(t) for t in elem.tspans]))
        o.empty_as_null("vertical_scale", elem.vertical_scale)
        o.empty_as_null("xml_lang", elem.xml_lang)
    elif isinstance(elem, ReferenceElem):
        o.str("type", "live")
        o.str("kind", "reference")
        o.str("target", elem.target)
        _common_fields(o, elem)
        # Symbols P4 (SYMBOLS.md §4 / Fork F2): the instance transform field
        # (distinct from the render CTM, which ``_common_fields`` emits as the
        # ``transform`` key) is emitted as a separate ``instance_transform``
        # key, and ONLY when set — omitting it when None keeps existing
        # reference fixtures byte-identical.
        if elem.instance_transform is not None:
            o.raw("instance_transform",
                  _transform_json(elem.instance_transform))
    elif isinstance(elem, CompoundShape):
        o.str("type", "live")
        o.str("kind", "compound_shape")
        # `operation` was previously omitted (a round-trip bug, since the
        # reader had no live arm at all); now emitted so compound shapes
        # round-trip through test_json.
        o.str("operation", elem.operation.value)
        _common_fields(o, elem)
        children = [_element_json(c) for c in elem.operands]
        o.raw("children", _json_array(children))
    elif isinstance(elem, RecordedElem):
        # RECORDED_ELEMENTS.md §8: type=live + kind=recorded, plus the
        # by-id inputs and the normalized recipe ops, canonicalized so the
        # recorded element serializes byte-identically across apps.
        o.str("type", "live")
        o.str("kind", "recorded")
        _common_fields(o, elem)
        inputs = [_canonical_value(i) for i in elem.inputs]
        o.raw("inputs", _json_array(inputs))
        o.raw("ops", ops_json(elem.ops))
    elif isinstance(elem, GeneratedElem):
        # CONCEPTS.md §6: type=live + kind=generated, plus the concept id and
        # the canonicalized params, so the generated element serializes
        # byte-identically across apps.
        o.str("type", "live")
        o.str("kind", "generated")
        _common_fields(o, elem)
        o.str("concept", elem.concept_id)
        o.raw("params", _canonical_value(elem.params))
    elif isinstance(elem, TransformedElem):
        o.str("type", "live")
        o.str("kind", "transformed")
        _common_fields(o, elem)
        o.raw("child", _element_json(elem.child))
        o.raw("matrix", _transform_json(elem.matrix))
        o.bool_("scale_strokes", elem.scale_strokes)
    _extended_element_fields(o, elem)
    return o.build()


# ------------------------------------------------------------------ #
# Selection serializer                                                #
# ------------------------------------------------------------------ #

def _selection_json(sel) -> str:
    """A selection as canonical JSON, in its own order (a plain set, which has
    none, in path order: ``Selection.of``)."""
    entries = []
    for es in Selection.of(sel):
        o = _JsonObj()
        if isinstance(es.kind, _SelectionAll):
            o.str("kind", "all")
        elif isinstance(es.kind, _SelectionPartial):
            indices = ",".join(str(i) for i in es.kind.cps)
            o.raw("kind", f'{{"partial":[{indices}]}}')
        path = ",".join(str(i) for i in es.path)
        o.raw("path", f"[{path}]")
        entries.append((list(es.path), o.build()))
    # In the selection's OWN order, never sorted and never deduplicated
    # (D6): Rust's `selection_json` emits its Vec as given, so an order or a
    # missing insertion guard is visible in every multi-entry golden.
    items = [json for _, json in entries]
    return _json_array(items)


# ------------------------------------------------------------------ #
# Document serializer (public API)                                    #
# ------------------------------------------------------------------ #

def _artboard_json(ab):
    o = _JsonObj()
    o.str("id", ab.id)
    o.str("name", ab.name)
    o.num("x", ab.x)
    o.num("y", ab.y)
    o.num("width", ab.width)
    o.num("height", ab.height)
    o.str("fill", ab.fill)
    o.bool_("show_center_mark", ab.show_center_mark)
    o.bool_("show_cross_hairs", ab.show_cross_hairs)
    o.bool_("show_video_safe_areas", ab.show_video_safe_areas)
    o.num("video_ruler_pixel_aspect_ratio", ab.video_ruler_pixel_aspect_ratio)
    return o.build()


def _artboards_json(artboards):
    return "[" + ",".join(_artboard_json(a) for a in artboards) + "]"


def _artboard_options_json(opts):
    o = _JsonObj()
    o.bool_("fade_region_outside_artboard", opts.fade_region_outside_artboard)
    o.bool_("update_while_dragging", opts.update_while_dragging)
    return o.build()


def _document_setup_json(s):
    o = _JsonObj()
    o.num("bleed_bottom", s.bleed_bottom)
    o.num("bleed_left", s.bleed_left)
    o.num("bleed_right", s.bleed_right)
    o.num("bleed_top", s.bleed_top)
    o.bool_("bleed_uniform", s.bleed_uniform)
    o.bool_("discard_white_overprint", s.discard_white_overprint)
    o.str("grid_color", s.grid_color)
    o.num("grid_size", s.grid_size)
    o.bool_("highlight_substituted_glyphs", s.highlight_substituted_glyphs)
    # The page flags (OPACITY.md §Page-level items) are written only when true,
    # so every document written before they existed keeps its canonical bytes.
    if s.page_isolated_blending:
        o.bool_("page_isolated_blending", True)
    if s.page_knockout_group:
        o.bool_("page_knockout_group", True)
    o.str("paper_color", s.paper_color)
    o.bool_("show_images_outline", s.show_images_outline)
    o.bool_("simulate_colored_paper", s.simulate_colored_paper)
    o.str("transparency_flattener_preset", s.transparency_flattener_preset.value)
    return o.build()


def _advanced_json(a):
    o = _JsonObj()
    o.str("overprint_flattener_preset", a.overprint_flattener_preset.value)
    o.bool_("print_as_bitmap", a.print_as_bitmap)
    return o.build()


def _color_management_json(c):
    o = _JsonObj()
    o.str("color_handling", c.color_handling.value)
    o.str("document_profile", c.document_profile)
    o.bool_("preserve_rgb_numbers", c.preserve_rgb_numbers)
    o.str("printer_profile", c.printer_profile)
    o.str("rendering_intent", c.rendering_intent.value)
    return o.build()


def _graphics_json(g):
    o = _JsonObj()
    o.bool_("compatible_gradient_printing", g.compatible_gradient_printing)
    o.str("data_format", g.data_format.value)
    o.num("flatness", g.flatness)
    o.str("font_download", g.font_download.value)
    o.str("postscript_level", g.postscript_level.value)
    o.num("raster_effects_resolution", g.raster_effects_resolution)
    return o.build()


def _ink_override_json(ink):
    o = _JsonObj()
    o.num("angle", ink.angle)
    o.str("dot_shape", ink.dot_shape.value)
    o.num("frequency", ink.frequency)
    o.str("name", ink.name)
    o.bool_("print", ink.print)
    return o.build()


def _inks_json(inks):
    items = [_ink_override_json(i) for i in inks]
    return _json_array(items)


def _output_json(out):
    o = _JsonObj()
    o.bool_("convert_spot_to_process", out.convert_spot_to_process)
    o.str("emulsion", out.emulsion.value)
    o.str("image_polarity", out.image_polarity.value)
    o.raw("inks", _inks_json(out.inks))
    o.str("mode", out.mode.value)
    o.bool_("overprint_black", out.overprint_black)
    o.str("printer_resolution", out.printer_resolution)
    return o.build()


def _marks_and_bleed_json(m):
    o = _JsonObj()
    o.bool_("all_printer_marks", m.all_printer_marks)
    o.num("bleed_bottom", m.bleed_bottom)
    o.num("bleed_left", m.bleed_left)
    o.num("bleed_right", m.bleed_right)
    o.num("bleed_top", m.bleed_top)
    o.bool_("color_bars", m.color_bars)
    o.num("mark_offset", m.mark_offset)
    o.bool_("page_information", m.page_information)
    o.str("printer_mark_type", m.printer_mark_type.value)
    o.bool_("registration_marks", m.registration_marks)
    o.num("trim_mark_weight", m.trim_mark_weight)
    o.bool_("trim_marks", m.trim_marks)
    o.bool_("use_document_bleed", m.use_document_bleed)
    return o.build()


def _print_preferences_json(p):
    o = _JsonObj()
    o.raw("advanced", _advanced_json(p.advanced))
    o.str("artboard_range", p.artboard_range)
    o.str("artboard_range_mode", p.artboard_range_mode.value)
    o.bool_("auto_rotate", p.auto_rotate)
    o.bool_("collate", p.collate)
    o.raw("color_management", _color_management_json(p.color_management))
    o.int_("copies", p.copies)
    o.num("custom_scale", p.custom_scale)
    o.raw("graphics", _graphics_json(p.graphics))
    o.bool_("ignore_artboards", p.ignore_artboards)
    o.raw("marks_and_bleed", _marks_and_bleed_json(p.marks_and_bleed))
    o.num("media_height", p.media_height)
    o.str("media_size", p.media_size.value)
    o.num("media_width", p.media_width)
    o.str("orientation", p.orientation.value)
    o.raw("output", _output_json(p.output))
    o.num("placement_x", p.placement_x)
    o.num("placement_y", p.placement_y)
    o.str("preset_name", p.preset_name)
    o.str("print_layers", p.print_layers.value)
    if p.printer_name is None:
        o.raw("printer_name", "null")
    else:
        o.str("printer_name", p.printer_name)
    o.bool_("reverse_order", p.reverse_order)
    o.str("scaling_mode", p.scaling_mode.value)
    o.bool_("skip_blank_artboards", p.skip_blank_artboards)
    o.num("tile_overlap_h", p.tile_overlap_h)
    o.num("tile_overlap_v", p.tile_overlap_v)
    o.str("tile_range", p.tile_range)
    o.bool_("transverse", p.transverse)
    return o.build()


def document_to_test_json(doc: Document) -> str:
    """Serialize a Document to canonical test JSON.

    The output is a compact JSON string with sorted keys and normalized
    floats, suitable for byte-for-byte cross-language comparison.

    Artboards and artboard_options are omitted from the output when
    they carry defaults (empty list, default options) so the byte-for-
    byte contract with legacy fixtures (which predate artboards) still
    holds.
    """
    layers = [_element_json(l) for l in doc.layers]
    o = _pages(doc)
    o.raw("layers", _json_array(layers))
    o.int_("selected_layer", doc.selected_layer)
    o.raw("selection", _selection_json(doc.selection))
    # Symbols (master store, SYMBOLS.md §5): emit only when non-empty so
    # existing fixtures stay byte-identical, mirroring print_preferences /
    # artboards. Masters are sorted by id (the §2 deterministic-order rule);
    # an id-less master sorts as the empty string.
    if doc.symbols:
        o.raw("symbols", _symbols_json(doc.symbols))
    return o.build()


def _pages(doc):
    """What a document says of its pages, each part only where it is not the
    default."""
    from document.artboard import ArtboardOptions
    from document.document_setup import DocumentSetup
    from document.print_preferences import PrintPreferences
    o = _JsonObj()
    if doc.artboard_options != ArtboardOptions():
        o.raw("artboard_options", _artboard_options_json(doc.artboard_options))
    if len(doc.artboards) > 0:
        o.raw("artboards", _artboards_json(doc.artboards))
    if doc.document_setup != DocumentSetup():
        o.raw("document_setup", _document_setup_json(doc.document_setup))
    if doc.print_preferences != PrintPreferences():
        o.raw("print_preferences", _print_preferences_json(doc.print_preferences))
    return o


def pages_json(doc) -> str | None:
    """The artboards, their options, the Document Setup and the print preferences
    as one canonical JSON text, the binary format's; ``None`` at their defaults.
    Mirrors Rust ``pages_json``."""
    text = _pages(doc).build()
    return None if text == "{}" else text


def read_pages_json(text: str) -> dict:
    """The fields of a ``Document`` that :func:`pages_json` wrote."""
    return _read_pages(json.loads(text))


def _read_pages(d: dict) -> dict:
    return {
        "artboards": _parse_artboards(d.get("artboards", [])),
        "artboard_options": _parse_artboard_options(d.get("artboard_options", None)),
        "document_setup": _parse_document_setup(d.get("document_setup", None)),
        "print_preferences": _parse_print_preferences(d.get("print_preferences", None)),
    }


def _symbols_json(symbols) -> str:
    """Serialize the master store as a sorted-by-id JSON array of element JSON.
    Sorting is on `id` (id-less masters sort as the empty string) so the
    output is deterministic regardless of storage order (SYMBOLS.md §2)."""
    sorted_masters = sorted(symbols, key=lambda m: getattr(m, "id", None) or "")
    items = [_element_json(m) for m in sorted_masters]
    return _json_array(items)


# ------------------------------------------------------------------ #
# JSON parser helpers                                                 #
# ------------------------------------------------------------------ #

_LINECAP_MAP = {v.value: v for v in LineCap}
_LINEJOIN_MAP = {v.value: v for v in LineJoin}
_VISIBILITY_MAP = {"invisible": Visibility.INVISIBLE,
                   "outline": Visibility.OUTLINE,
                   "preview": Visibility.PREVIEW}


def _parse_color(d: dict) -> Color:
    a_raw = d.get("a")
    a = (
        float(a_raw)
        if isinstance(a_raw, (int, float)) and not isinstance(a_raw, bool) and math.isfinite(a_raw)
        else 1.0
    )
    space = d.get("space", "rgb")
    if space == "rgb":
        return RgbColor(r=d["r"], g=d["g"], b=d["b"], a=a)
    elif space == "hsb":
        return HsbColor(h=d["h"], s=d["s"], b=d["b"], a=a)
    elif space == "cmyk":
        return CmykColor(c=d["c"], m=d["m"], y=d["y"], k=d["k"], a=a)
    raise ValueError(f"Unknown color space: {space}")


def _parse_fill(d) -> Fill | None:
    if d is None:
        return None
    return Fill(color=_parse_color(d["color"]), opacity=d.get("opacity", 1.0))


def _parse_stroke(d) -> Stroke | None:
    if d is None:
        return None
    # The four extended stroke keys; absent means the default, matching the
    # writer's identity-omission convention. Mirrors the Rust `parse_stroke`,
    # including its cap of six dash entries.
    return Stroke(
        color=_parse_color(d["color"]),
        width=d["width"],
        linecap=_LINECAP_MAP[d["linecap"]],
        linejoin=_LINEJOIN_MAP[d["linejoin"]],
        opacity=d.get("opacity", 1.0),
        miter_limit=float(d.get("miter_limit", 10.0)),
        align=_enum_or(StrokeAlign, d.get("align"), StrokeAlign.CENTER),
        dash_pattern=tuple(float(x) for x in (d.get("dash_pattern") or [])[:6]),
        dash_align_anchors=bool(d.get("dash_align_anchors", False)),
        dash_offset=(
            float(d["dash_offset"])
            if "dash_offset" in d and d["dash_offset"] is not None
            and math.isfinite(float(d["dash_offset"])) and float(d["dash_offset"]) != 0.0
            else 0.0
        ),
        # The five arrowhead keys, absent when default (the writer's
        # identity omission). Mirrors the Rust `parse_stroke`.
        start_arrow=_enum_or(Arrowhead, d.get("start_arrow"), Arrowhead.NONE),
        end_arrow=_enum_or(Arrowhead, d.get("end_arrow"), Arrowhead.NONE),
        start_arrow_scale=float(d.get("start_arrow_scale", 100.0)),
        end_arrow_scale=float(d.get("end_arrow_scale", 100.0)),
        arrow_align=_enum_or(ArrowAlign, d.get("arrow_align"), ArrowAlign.TIP_AT_END),
    )


def _enum_or(enum_cls, value, default):
    """`enum_cls(value)`, or `default` when the value is absent or unknown
    (the ports' `match ... _ => default`)."""
    try:
        return enum_cls(value)
    except ValueError:
        return default


def _json_num(v, default: float) -> float:
    if isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v):
        return float(v)
    return default


def _json_bool(v, default: bool) -> bool:
    return v if isinstance(v, bool) else default


def _json_str(v) -> str | None:
    return v if isinstance(v, str) else None


def _parse_color_lenient(d) -> Color:
    if not isinstance(d, dict):
        return RgbColor(r=0.0, g=0.0, b=0.0, a=0.0)
    space = d.get("space") if isinstance(d.get("space"), str) else "rgb"
    if space == "hsb":
        return HsbColor(
            h=_json_num(d.get("h"), 0.0),
            s=_json_num(d.get("s"), 0.0),
            b=_json_num(d.get("b"), 0.0),
            a=_json_num(d.get("a"), 0.0),
        )
    if space == "cmyk":
        return CmykColor(
            c=_json_num(d.get("c"), 0.0),
            m=_json_num(d.get("m"), 0.0),
            y=_json_num(d.get("y"), 0.0),
            k=_json_num(d.get("k"), 0.0),
            a=_json_num(d.get("a"), 0.0),
        )
    return RgbColor(
        r=_json_num(d.get("r"), 0.0),
        g=_json_num(d.get("g"), 0.0),
        b=_json_num(d.get("b"), 0.0),
        a=_json_num(d.get("a"), 0.0),
    )


def parse_gradient(v) -> Gradient | None:
    if not isinstance(v, dict):
        return None
    raw_stops = v.get("stops")
    stops_in = raw_stops if isinstance(raw_stops, list) else []
    raw_nodes = v.get("nodes")
    nodes_in = raw_nodes if isinstance(raw_nodes, list) else []
    return Gradient(
        type=_enum_or(GradientType, _json_str(v.get("type")), GradientType.LINEAR),
        angle=_json_num(v.get("angle"), 0.0),
        aspect_ratio=_json_num(v.get("aspect_ratio"), 100.0),
        method=_enum_or(GradientMethod, _json_str(v.get("method")), GradientMethod.CLASSIC),
        dither=_json_bool(v.get("dither"), False),
        stroke_sub_mode=_enum_or(StrokeSubMode, _json_str(v.get("stroke_sub_mode")),
                                 StrokeSubMode.WITHIN),
        **gradient_place(v),
        stops=tuple(
            GradientStop(
                color="#" + _parse_color_lenient(st.get("color") if isinstance(st, dict) else None).to_hex(),
                location=_json_num(st.get("location") if isinstance(st, dict) else None, 0.0),
                opacity=_json_num(st.get("opacity") if isinstance(st, dict) else None, 100.0),
                midpoint_to_next=_json_num(st.get("midpoint_to_next") if isinstance(st, dict) else None, 50.0),
            )
            for st in stops_in),
        nodes=tuple(
            GradientNode(
                x=_json_num(n.get("x") if isinstance(n, dict) else None, 0.0),
                y=_json_num(n.get("y") if isinstance(n, dict) else None, 0.0),
                color="#" + _parse_color_lenient(n.get("color") if isinstance(n, dict) else None).to_hex(),
                opacity=_json_num(n.get("opacity") if isinstance(n, dict) else None, 100.0),
                spread=_json_num(n.get("spread") if isinstance(n, dict) else None, 25.0),
            )
            for n in nodes_in),
    ).from_before(says_radius=v.get("radius") is not None)


def _parse_mask(v) -> Mask | None:
    if not isinstance(v, dict) or v.get("subtree") is None:
        return None
    return Mask(subtree=_parse_element(v["subtree"]),
                clip=bool(v.get("clip", True)),
                invert=bool(v.get("invert", False)),
                disabled=bool(v.get("disabled", False)),
                linked=bool(v.get("linked", True)),
                unlink_transform=_parse_transform(v.get("unlink_transform")))


def _parse_width_points(v) -> tuple[StrokeWidthPoint, ...]:
    return tuple(StrokeWidthPoint(t=float(p.get("t", 0.0)),
                                  width_left=float(p.get("width_left", 0.0)),
                                  width_right=float(p.get("width_right", 0.0)))
                 for p in v or [])


def _parse_transform(d) -> Transform | None:
    if d is None:
        return None
    return Transform(a=d["a"], b=d["b"], c=d["c"],
                     d=d["d"], e=d["e"], f=d["f"])


def _parse_common(d: dict) -> dict:
    """Extract the common Element fields shared by all element types,
    including the optional ``name`` (None when the JSON value is
    ``null`` or missing)."""
    return dict(
        locked=d["locked"],
        opacity=d["opacity"],
        transform=_parse_transform(d["transform"]),
        visibility=_VISIBILITY_MAP[d["visibility"]],
        name=d.get("name"),
        id=d.get("id"),
    )


def _parse_path_command(d: dict):
    """Parse a single path command dict into its PathCommand dataclass."""
    cmd = d["cmd"]
    if cmd == "M":
        return MoveTo(x=d["x"], y=d["y"])
    elif cmd == "L":
        return LineToCmd(x=d["x"], y=d["y"])
    elif cmd == "C":
        return CurveTo(x1=d["x1"], y1=d["y1"], x2=d["x2"], y2=d["y2"],
                        x=d["x"], y=d["y"])
    elif cmd == "S":
        return SmoothCurveTo(x2=d["x2"], y2=d["y2"], x=d["x"], y=d["y"])
    elif cmd == "Q":
        return QuadTo(x1=d["x1"], y1=d["y1"], x=d["x"], y=d["y"])
    elif cmd == "T":
        return SmoothQuadTo(x=d["x"], y=d["y"])
    elif cmd == "A":
        return ArcTo(rx=d["rx"], ry=d["ry"], x_rotation=d["x_rotation"],
                     large_arc=d["large_arc"], sweep=d["sweep"],
                     x=d["x"], y=d["y"])
    elif cmd == "Z":
        return ClosePath()
    raise ValueError(f"Unknown path command: {cmd}")


def _parse_points(lst: list) -> tuple[tuple[float, float], ...]:
    return tuple((p[0], p[1]) for p in lst)


def _parse_content_or_tspans(d: dict) -> str:
    """Parse the Text / TextPath ``content`` field. Accepts the
    canonical ``tspans`` array (concatenates each tspan's content) or
    the legacy ``content: "..."`` string."""
    tspans = d.get("tspans")
    if tspans is not None:
        return "".join(t.get("content", "") for t in tspans)
    return d.get("content", "")


def _parse_tspan_fill(v):
    if v is None:
        return None
    if v == "none":
        return "none"
    if isinstance(v, dict):
        return _parse_fill(v)
    return None


def _parse_tspan_stroke(v):
    if v is None:
        return None
    if v == "none":
        return "none"
    if isinstance(v, dict):
        return _parse_stroke(v)
    return None


def _parse_tspan(d: dict):
    """Parse a single tspan dict from canonical JSON. Every override
    field is optional; missing / null values stay as None so the
    tspan inherits from the parent Text."""
    from geometry.tspan import Tspan
    from geometry.element import Transform as TransformT
    decor_raw = d.get("text_decoration")
    decor = tuple(decor_raw) if isinstance(decor_raw, list) else None
    tr_raw = d.get("transform")
    if isinstance(tr_raw, dict):
        transform = TransformT(
            a=tr_raw.get("a", 1.0), b=tr_raw.get("b", 0.0),
            c=tr_raw.get("c", 0.0), d=tr_raw.get("d", 1.0),
            e=tr_raw.get("e", 0.0), f=tr_raw.get("f", 0.0))
    else:
        transform = None
    return Tspan(
        id=int(d.get("id", 0)),
        content=d.get("content", ""),
        baseline_shift=d.get("baseline_shift"),
        dx=d.get("dx"),
        fill=_parse_tspan_fill(d.get("fill")),
        stroke=_parse_tspan_stroke(d.get("stroke")),
        font_family=d.get("font_family"),
        font_size=d.get("font_size"),
        font_style=d.get("font_style"),
        font_variant=d.get("font_variant"),
        font_weight=d.get("font_weight"),
        jas_aa_mode=d.get("jas_aa_mode"),
        jas_fractional_widths=d.get("jas_fractional_widths"),
        jas_kerning_mode=d.get("jas_kerning_mode"),
        jas_no_break=d.get("jas_no_break"),
        letter_spacing=d.get("letter_spacing"),
        line_height=d.get("line_height"),
        rotate=d.get("rotate"),
        style_name=d.get("style_name"),
        text_decoration=decor,
        text_rendering=d.get("text_rendering"),
        text_transform=d.get("text_transform"),
        transform=transform,
        xml_lang=d.get("xml_lang"),
        jas_role=d.get("jas_role"),
        jas_list_style=d.get("jas_list_style"),
        text_align=d.get("text_align"),
        text_align_last=d.get("text_align_last"),
        jas_single_word_justify=d.get("jas_single_word_justify"),
        jas_hyphenate=d.get("jas_hyphenate"),
        jas_hanging_punctuation=d.get("jas_hanging_punctuation"),
        jas_hyphenate_capitalized=d.get("jas_hyphenate_capitalized"),
        jas_left_indent=d.get("jas_left_indent"),
        jas_right_indent=d.get("jas_right_indent"),
        text_indent=d.get("text_indent"),
        jas_space_before=d.get("jas_space_before"),
        jas_space_after=d.get("jas_space_after"),
        jas_word_spacing_min=d.get("jas_word_spacing_min"),
        jas_word_spacing_desired=d.get("jas_word_spacing_desired"),
        jas_word_spacing_max=d.get("jas_word_spacing_max"),
        jas_letter_spacing_min=d.get("jas_letter_spacing_min"),
        jas_letter_spacing_desired=d.get("jas_letter_spacing_desired"),
        jas_letter_spacing_max=d.get("jas_letter_spacing_max"),
        jas_glyph_scaling_min=d.get("jas_glyph_scaling_min"),
        jas_glyph_scaling_desired=d.get("jas_glyph_scaling_desired"),
        jas_glyph_scaling_max=d.get("jas_glyph_scaling_max"),
        jas_auto_leading=d.get("jas_auto_leading"),
        jas_hyphenate_min_word=d.get("jas_hyphenate_min_word"),
        jas_hyphenate_min_before=d.get("jas_hyphenate_min_before"),
        jas_hyphenate_min_after=d.get("jas_hyphenate_min_after"),
        jas_hyphenate_limit=d.get("jas_hyphenate_limit"),
        jas_hyphenate_zone=d.get("jas_hyphenate_zone"),
        jas_hyphenate_bias=d.get("jas_hyphenate_bias"),
    )


def _parse_tspans_field(d: dict):
    """Return a tuple of parsed Tspans when the JSON has a ``tspans``
    array, else ``None`` so the caller can let ``Text.__post_init__``
    derive a single-tspan default from content."""
    tspans = d.get("tspans")
    if tspans is None:
        return None
    return tuple(_parse_tspan(t) for t in tspans)


def _parse_text_decoration_field(v) -> str:
    """Accept the canonical text_decoration shape (a sorted array of
    CSS tokens) or the legacy CSS string. Returns the space-separated
    CSS string the ``Text.text_decoration: str`` field stores."""
    if isinstance(v, list):
        return " ".join(v) if v else "none"
    if isinstance(v, str):
        return v
    return "none"


# ------------------------------------------------------------------ #
# Element parser                                                      #
# ------------------------------------------------------------------ #

def _parse_element(d: dict) -> Element:
    """Parse a JSON dict into an Element."""
    return _apply_extended_element_fields(_parse_element_base(d), d)


def _apply_extended_element_fields(elem: Element, d: dict) -> Element:
    """Read back the twelve fields `_extended_element_fields` writes.

    A post-pass over the built element rather than a change to every
    constructor call in `_parse_element_base`, so every kind that can hold a
    field gets it from ONE place and a new kind cannot silently miss one.
    A field is set only on a kind whose dataclass has it. Mirrors the Rust
    `apply_extended_element_fields`.
    """
    import dataclasses
    have = {f.name for f in dataclasses.fields(elem)}
    wanted = {
        "blend_mode": _enum_or(BlendMode, d.get("mode"), BlendMode.NORMAL),
        "mask": _parse_mask(d.get("mask")),
        "tool_origin": d.get("tool_origin"),
        "fill_gradient": parse_gradient(d.get("fill_gradient")),
        "stroke_gradient": parse_gradient(d.get("stroke_gradient")),
        "width_points": _parse_width_points(d.get("width_points")),
        "stroke_brush": d.get("stroke_brush"),
        "stroke_brush_overrides": d.get("stroke_brush_overrides"),
        "isolated_blending": bool(d.get("isolated_blending", False)),
        "knockout_group": bool(d.get("knockout_group", False)),
        "color": normalize_layer_color(d.get("color")),
        "prints": d.get("print") is not False,
    }
    changes = {k: v for k, v in wanted.items()
               if k in have and getattr(elem, k) != v}
    return dataclasses.replace(elem, **changes) if changes else elem


def _parse_element_base(d: dict) -> Element:
    """Build an Element from its per-kind keys. The extended fields are
    applied by `_parse_element`."""
    typ = d["type"]
    common = _parse_common(d)

    if typ == "layer":
        # After Layer.name → common-name merge, Layer reads name from
        # the common path like every other element (already in
        # `common["name"]` if present).
        children = tuple(_parse_element(c) for c in d["children"])
        return Layer(children=children, **common)
    elif typ == "group":
        children = tuple(_parse_element(c) for c in d["children"])
        return Group(children=children, **common)
    elif typ == "line":
        return Line(x1=d["x1"], y1=d["y1"], x2=d["x2"], y2=d["y2"],
                    stroke=_parse_stroke(d["stroke"]), **common)
    elif typ == "rect":
        return Rect(x=d["x"], y=d["y"], width=d["width"], height=d["height"],
                    rx=d["rx"], ry=d["ry"],
                    fill=_parse_fill(d["fill"]),
                    stroke=_parse_stroke(d["stroke"]), **common)
    elif typ == "circle":
        # ONE ROUND KIND (2026-07-30). Deliberately NOT tolerant, unlike the
        # binary codec's legacy tag: a stray "circle" must fail loudly, or an
        # implementation could keep writing the old kind and it would read as
        # agreement. A round shape is an ellipse with rx == ry.
        raise ValueError("the canonical test-JSON has no circle kind "
                         "(one round kind): a round shape is an ellipse "
                         "with rx == ry")
    elif typ == "ellipse":
        return Ellipse(cx=d["cx"], cy=d["cy"], rx=d["rx"], ry=d["ry"],
                       fill=_parse_fill(d["fill"]),
                       stroke=_parse_stroke(d["stroke"]), **common)
    elif typ == "polyline":
        return Polyline(points=_parse_points(d["points"]),
                        fill=_parse_fill(d["fill"]),
                        stroke=_parse_stroke(d["stroke"]), **common)
    elif typ == "polygon":
        return Polygon(points=_parse_points(d["points"]),
                       fill=_parse_fill(d["fill"]),
                       stroke=_parse_stroke(d["stroke"]), **common)
    elif typ == "path":
        cmds = tuple(_parse_path_command(c) for c in d["d"])
        # Absent means the nonzero default, the serializer's omission.
        return Path(d=cmds,
                    fill=_parse_fill(d["fill"]),
                    stroke=_parse_stroke(d["stroke"]),
                    fill_rule=(FillRule.EVENODD if d.get("fill_rule") == "evenodd"
                               else FillRule.NONZERO),
                    **common)
    elif typ == "text":
        tspans = _parse_tspans_field(d)
        tspans_kw = {"tspans": tspans} if tspans is not None else {}
        # Absent keys take the defaults the Rust reader gives them
        # (`parse_element`'s text arm): sans-serif, normal, normal, 0.
        return Text(x=d["x"], y=d["y"],
                    content=_parse_content_or_tspans(d),
                    font_family=d.get("font_family", "sans-serif"),
                    font_size=d["font_size"],
                    font_weight=d.get("font_weight", "normal"),
                    font_style=d.get("font_style", "normal"),
                    text_decoration=_parse_text_decoration_field(d.get("text_decoration")),
                    text_transform=d.get("text_transform") or "",
                    font_variant=d.get("font_variant") or "",
                    baseline_shift=d.get("baseline_shift") or "",
                    line_height=d.get("line_height") or "",
                    letter_spacing=d.get("letter_spacing") or "",
                    xml_lang=d.get("xml_lang") or "",
                    aa_mode=d.get("jas_aa_mode") or "",
                    rotate=d.get("rotate") or "",
                    horizontal_scale=d.get("horizontal_scale") or "",
                    vertical_scale=d.get("vertical_scale") or "",
                    kerning=d.get("jas_kerning_mode") or "",
                    text_anchor=d.get("text_anchor") or "",
                    width=d.get("width", 0.0), height=d.get("height", 0.0),
                    fill=_parse_fill(d["fill"]),
                    stroke=_parse_stroke(d["stroke"]), **tspans_kw, **common)
    elif typ == "text_path":
        cmds = tuple(_parse_path_command(c) for c in d["d"])
        tspans = _parse_tspans_field(d)
        tspans_kw = {"tspans": tspans} if tspans is not None else {}
        return TextPath(d=cmds,
                        content=_parse_content_or_tspans(d),
                        start_offset=d.get("start_offset", 0.0),
                        font_family=d.get("font_family", "sans-serif"),
                        font_size=d["font_size"],
                        font_weight=d.get("font_weight", "normal"),
                        font_style=d.get("font_style", "normal"),
                        text_decoration=_parse_text_decoration_field(d.get("text_decoration")),
                        text_transform=d.get("text_transform") or "",
                        font_variant=d.get("font_variant") or "",
                        baseline_shift=d.get("baseline_shift") or "",
                        line_height=d.get("line_height") or "",
                        letter_spacing=d.get("letter_spacing") or "",
                        xml_lang=d.get("xml_lang") or "",
                        aa_mode=d.get("jas_aa_mode") or "",
                        rotate=d.get("rotate") or "",
                        horizontal_scale=d.get("horizontal_scale") or "",
                        vertical_scale=d.get("vertical_scale") or "",
                        kerning=d.get("jas_kerning_mode") or "",
                        text_anchor=d.get("text_anchor") or "",
                        fill=_parse_fill(d["fill"]),
                        stroke=_parse_stroke(d["stroke"]),
                        **tspans_kw, **common)
    elif typ == "live":
        kind = d.get("kind", "")
        # The paint the live element holds itself; an absent key is none.
        paint = dict(fill=_parse_fill(d.get("fill")),
                     stroke=_parse_stroke(d.get("stroke")))
        if kind == "compound_shape":
            op = CompoundOperation(d.get("operation", "union"))
            operands = tuple(_parse_element(c) for c in d.get("children", []))
            return CompoundShape(operation=op, operands=operands,
                                 **paint, **common)
        elif kind == "reference":
            # Symbols P4: the instance transform field rides the
            # ``instance_transform`` key (absent ⇒ None / null ⇒ None),
            # distinct from the render CTM in ``transform`` (SYMBOLS.md §4 /
            # Fork F2).
            return ReferenceElem(
                target=d.get("target", ""),
                instance_transform=_parse_transform(d.get("instance_transform")),
                **paint, **common)
        elif kind == "recorded":
            # RecordedElem is a first-class element with its own id / name,
            # so it accepts the full common kwargs (RECORDED_ELEMENTS.md §8).
            inputs = tuple(d.get("inputs", []))
            return RecordedElem(ops=parse_ops(d.get("ops")), inputs=inputs, **paint, **common)
        elif kind == "generated":
            # GeneratedElem is a first-class element with its own id / name,
            # so it accepts the full common kwargs (CONCEPTS.md §6).
            return GeneratedElem(
                concept_id=d.get("concept", ""),
                params=dict(d.get("params", {})),
                **paint, **common)
        elif kind == "transformed":
            # Strict, like Rust's parse_element: a wrapper with no matrix
            # or no boolean scale_strokes is refused, never defaulted.
            raw_matrix = d.get("matrix")
            if (not isinstance(raw_matrix, dict)
                    or not all(k in raw_matrix for k in ("a", "b", "c", "d", "e", "f"))):
                raise ValueError(f"transformed: no matrix in {d}")
            matrix = _parse_transform(raw_matrix)
            if matrix is None:
                raise ValueError(f"transformed: no matrix in {d}")
            scale_strokes = d.get("scale_strokes")
            if not isinstance(scale_strokes, bool):
                raise ValueError(f"transformed: no scale_strokes in {d}")
            child = _parse_element(d["child"])
            return TransformedElem(
                child=child,
                matrix=matrix,
                scale_strokes=scale_strokes,
                **common)
        raise ValueError(f"Unknown live kind: {kind}")
    raise ValueError(f"Unknown element type: {typ}")


# ------------------------------------------------------------------ #
# Selection parser                                                    #
# ------------------------------------------------------------------ #

def _parse_selection(lst: list) -> frozenset[ElementSelection]:
    entries: list[ElementSelection] = []
    for item in lst:
        path = tuple(item["path"])
        kind_val = item["kind"]
        if kind_val == "all":
            kind = _SelectionAll()
        else:
            # kind_val is {"partial": [indices...]}
            kind = _SelectionPartial(SortedCps.from_iter(kind_val["partial"]))
        entries.append(ElementSelection(path=path, kind=kind))
    return frozenset(entries)


# ------------------------------------------------------------------ #
# Document parser (public API)                                        #
# ------------------------------------------------------------------ #

def parse_element_json(d: dict) -> Element:
    """Parse a canonical test JSON element dict into an Element."""
    return _parse_element(d)


def _parse_artboard(d: dict):
    from document.artboard import Artboard
    raw_aspect = d.get("video_ruler_pixel_aspect_ratio", 1.0) or 1.0
    return Artboard(
        id=d.get("id", ""),
        name=d.get("name", ""),
        x=float(d.get("x", 0.0)),
        y=float(d.get("y", 0.0)),
        width=float(d.get("width", 0.0)),
        height=float(d.get("height", 0.0)),
        fill=d.get("fill", "transparent"),
        show_center_mark=d.get("show_center_mark", False),
        show_cross_hairs=d.get("show_cross_hairs", False),
        show_video_safe_areas=d.get("show_video_safe_areas", False),
        video_ruler_pixel_aspect_ratio=float(raw_aspect),
    )


def _parse_artboards(v):
    if not isinstance(v, list):
        return ()
    return tuple(_parse_artboard(a) for a in v)


def _parse_artboard_options(v):
    from document.artboard import ArtboardOptions
    if not isinstance(v, dict):
        return ArtboardOptions()
    return ArtboardOptions(
        fade_region_outside_artboard=v.get("fade_region_outside_artboard", True),
        update_while_dragging=v.get("update_while_dragging", True),
    )


def _parse_document_setup(v):
    from document.document_setup import DocumentSetup
    from document.print_preferences import FlattenerPreset, _enum_from_string
    if not isinstance(v, dict):
        return DocumentSetup()
    d = DocumentSetup()
    return DocumentSetup(
        bleed_top=v.get("bleed_top", d.bleed_top),
        bleed_right=v.get("bleed_right", d.bleed_right),
        bleed_bottom=v.get("bleed_bottom", d.bleed_bottom),
        bleed_left=v.get("bleed_left", d.bleed_left),
        bleed_uniform=v.get("bleed_uniform", d.bleed_uniform),
        show_images_outline=v.get("show_images_outline", d.show_images_outline),
        highlight_substituted_glyphs=v.get(
            "highlight_substituted_glyphs", d.highlight_substituted_glyphs),
        grid_size=v.get("grid_size", d.grid_size),
        grid_color=v.get("grid_color", d.grid_color),
        paper_color=v.get("paper_color", d.paper_color),
        simulate_colored_paper=v.get(
            "simulate_colored_paper", d.simulate_colored_paper),
        transparency_flattener_preset=_enum_from_string(
            FlattenerPreset, v.get("transparency_flattener_preset", ""),
            d.transparency_flattener_preset),
        discard_white_overprint=v.get(
            "discard_white_overprint", d.discard_white_overprint),
        page_isolated_blending=(
            v["page_isolated_blending"]
            if isinstance(v.get("page_isolated_blending"), bool)
            else d.page_isolated_blending
        ),
        page_knockout_group=(
            v["page_knockout_group"]
            if isinstance(v.get("page_knockout_group"), bool)
            else d.page_knockout_group
        ),
    )


def _parse_advanced(v):
    from document.print_preferences import (
        Advanced, FlattenerPreset, _enum_from_string,
    )
    if not isinstance(v, dict):
        return Advanced()
    d = Advanced()
    return Advanced(
        print_as_bitmap=v.get("print_as_bitmap", d.print_as_bitmap),
        overprint_flattener_preset=_enum_from_string(
            FlattenerPreset, v.get("overprint_flattener_preset", ""),
            d.overprint_flattener_preset),
    )


def _parse_color_management(v):
    from document.print_preferences import (
        ColorManagement, ColorHandling, RenderingIntent, _enum_from_string,
    )
    if not isinstance(v, dict):
        return ColorManagement()
    d = ColorManagement()
    return ColorManagement(
        document_profile=v.get("document_profile", d.document_profile),
        color_handling=_enum_from_string(
            ColorHandling, v.get("color_handling", ""), d.color_handling),
        printer_profile=v.get("printer_profile", d.printer_profile),
        rendering_intent=_enum_from_string(
            RenderingIntent, v.get("rendering_intent", ""), d.rendering_intent),
        preserve_rgb_numbers=v.get("preserve_rgb_numbers", d.preserve_rgb_numbers),
    )


def _parse_graphics(v):
    from document.print_preferences import (
        Graphics, FontDownload, PostScriptLevel, DataFormat,
        _enum_from_string,
    )
    if not isinstance(v, dict):
        return Graphics()
    d = Graphics()
    return Graphics(
        flatness=v.get("flatness", d.flatness),
        font_download=_enum_from_string(
            FontDownload, v.get("font_download", ""), d.font_download),
        postscript_level=_enum_from_string(
            PostScriptLevel, v.get("postscript_level", ""), d.postscript_level),
        data_format=_enum_from_string(
            DataFormat, v.get("data_format", ""), d.data_format),
        compatible_gradient_printing=v.get(
            "compatible_gradient_printing", d.compatible_gradient_printing),
        raster_effects_resolution=v.get(
            "raster_effects_resolution", d.raster_effects_resolution),
    )


def _parse_ink_override(v):
    from document.print_preferences import (
        InkOverride, DotShape, _enum_from_string,
    )
    if not isinstance(v, dict):
        return InkOverride(name="")
    return InkOverride(
        name=v.get("name", ""),
        print=v.get("print", True),
        frequency=v.get("frequency", 75.0),
        angle=v.get("angle", 45.0),
        dot_shape=_enum_from_string(DotShape, v.get("dot_shape", ""), DotShape.ROUND),
    )


def _parse_output(v):
    from document.print_preferences import (
        Output, OutputMode, Emulsion, ImagePolarity, _enum_from_string,
    )
    if not isinstance(v, dict):
        return Output()
    d = Output()
    inks_raw = v.get("inks")
    if isinstance(inks_raw, list):
        inks = tuple(_parse_ink_override(i) for i in inks_raw)
    else:
        inks = d.inks
    return Output(
        mode=_enum_from_string(OutputMode, v.get("mode", ""), d.mode),
        emulsion=_enum_from_string(Emulsion, v.get("emulsion", ""), d.emulsion),
        image_polarity=_enum_from_string(
            ImagePolarity, v.get("image_polarity", ""), d.image_polarity),
        printer_resolution=v.get("printer_resolution", d.printer_resolution),
        convert_spot_to_process=v.get(
            "convert_spot_to_process", d.convert_spot_to_process),
        overprint_black=v.get("overprint_black", d.overprint_black),
        inks=inks,
    )


def _parse_marks_and_bleed(v):
    from document.print_preferences import (
        MarksAndBleed, PrinterMarkType, _enum_from_string,
    )
    if not isinstance(v, dict):
        return MarksAndBleed()
    d = MarksAndBleed()
    return MarksAndBleed(
        all_printer_marks=v.get("all_printer_marks", d.all_printer_marks),
        trim_marks=v.get("trim_marks", d.trim_marks),
        registration_marks=v.get("registration_marks", d.registration_marks),
        color_bars=v.get("color_bars", d.color_bars),
        page_information=v.get("page_information", d.page_information),
        printer_mark_type=_enum_from_string(
            PrinterMarkType, v.get("printer_mark_type", ""), d.printer_mark_type),
        trim_mark_weight=v.get("trim_mark_weight", d.trim_mark_weight),
        mark_offset=v.get("mark_offset", d.mark_offset),
        use_document_bleed=v.get("use_document_bleed", d.use_document_bleed),
        bleed_top=v.get("bleed_top", d.bleed_top),
        bleed_right=v.get("bleed_right", d.bleed_right),
        bleed_bottom=v.get("bleed_bottom", d.bleed_bottom),
        bleed_left=v.get("bleed_left", d.bleed_left),
    )


def _parse_print_preferences(v):
    from document.print_preferences import (
        PrintPreferences, ArtboardRangeMode, MediaSize, Orientation,
        PrintLayers, ScalingMode, _enum_from_string,
    )
    if not isinstance(v, dict):
        return PrintPreferences()
    d = PrintPreferences()
    return PrintPreferences(
        preset_name=v.get("preset_name", d.preset_name),
        printer_name=v.get("printer_name", d.printer_name),
        copies=v.get("copies", d.copies),
        collate=v.get("collate", d.collate),
        reverse_order=v.get("reverse_order", d.reverse_order),
        artboard_range_mode=_enum_from_string(
            ArtboardRangeMode, v.get("artboard_range_mode", ""), d.artboard_range_mode),
        artboard_range=v.get("artboard_range", d.artboard_range),
        ignore_artboards=v.get("ignore_artboards", d.ignore_artboards),
        skip_blank_artboards=v.get("skip_blank_artboards", d.skip_blank_artboards),
        media_size=_enum_from_string(MediaSize, v.get("media_size", ""), d.media_size),
        media_width=v.get("media_width", d.media_width),
        media_height=v.get("media_height", d.media_height),
        orientation=_enum_from_string(
            Orientation, v.get("orientation", ""), d.orientation),
        auto_rotate=v.get("auto_rotate", d.auto_rotate),
        transverse=v.get("transverse", d.transverse),
        print_layers=_enum_from_string(
            PrintLayers, v.get("print_layers", ""), d.print_layers),
        placement_x=v.get("placement_x", d.placement_x),
        placement_y=v.get("placement_y", d.placement_y),
        scaling_mode=_enum_from_string(
            ScalingMode, v.get("scaling_mode", ""), d.scaling_mode),
        custom_scale=v.get("custom_scale", d.custom_scale),
        tile_overlap_h=v.get("tile_overlap_h", d.tile_overlap_h),
        tile_overlap_v=v.get("tile_overlap_v", d.tile_overlap_v),
        tile_range=v.get("tile_range", d.tile_range),
        marks_and_bleed=_parse_marks_and_bleed(v.get("marks_and_bleed", None)),
        output=_parse_output(v.get("output", None)),
        graphics=_parse_graphics(v.get("graphics", None)),
        color_management=_parse_color_management(v.get("color_management", None)),
        advanced=_parse_advanced(v.get("advanced", None)),
    )


def test_json_to_document(json_str: str) -> Document:
    """Parse canonical test JSON into a Document.

    This is the inverse of document_to_test_json: given a JSON string
    produced by the serializer (from any language), reconstruct the
    equivalent Document value.
    """
    d = json.loads(json_str)
    layers = tuple(_parse_element(l) for l in d["layers"])
    selected_layer = d["selected_layer"]
    selection = _parse_selection(d["selection"])
    # Symbols (master store): absent key -> empty (legacy fixtures predate
    # symbols and stay byte-identical). Masters parse with the same
    # _parse_element as layer content.
    symbols = tuple(_parse_element(m) for m in d.get("symbols", []))
    return dedupe_element_ids(Document(
                    layers=layers, symbols=symbols,
                    selected_layer=selected_layer,
                    selection=selection, **_read_pages(d)))

# Prevent pytest from collecting this function as a test (the file name
# test_json.py matches pytest's test_*.py pattern).
test_json_to_document.__test__ = False  # type: ignore[attr-defined]
