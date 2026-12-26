"""Convert between Document and SVG format.

Internal coordinates are in points (pt). SVG coordinates are in pixels (px).
The conversion factor is 96/72 (CSS px per pt at 96 DPI).
"""

import dataclasses
import json
import math
import re
import xml.etree.ElementTree as ET
from xml.sax.saxutils import escape as _sax_escape

from document.document import Document
from geometry.normalize import _normalize_stroke, dedupe_element_ids, normalize_document
from geometry.element import (
    APPROX_CHAR_WIDTH_FACTOR,
    ArcTo, ArrowAlign, Arrowhead, BlendMode, Circle, ClosePath, Color, RgbColor, CompoundOperation,
    CompoundShape, CurveTo, Element, clear_ids, path_length, _path_bounds,
    Ellipse, Fill, Gradient, GradientStop, GradientType, Group, Layer, Mask, normalize_layer_color, Line, LineCap, LineJoin, LineTo, MoveTo, Path,
    PathCommand, Polygon, Polyline, QuadTo, Rect, RecordedElem, ReferenceElem,
    GeneratedElem, TransformedElem,
    SmoothCurveTo,
    SmoothQuadTo, SpreadMethod, Stroke, StrokeAlign, StrokeWidthPoint, Text, TextPath, Transform,
    FillRule, Visibility, _first_stop, with_fill_gradient, with_mask, with_stroke_gradient,
)
from geometry.live import COMPOUND_SCHEMA, without_carried_transform
from geometry.path_ops import plain_segments
from geometry.transformed import map_path_commands

_PT_TO_PX = 96.0 / 72.0
_ASCII_LOWER_TRANS = str.maketrans("ABCDEFGHIJKLMNOPQRSTUVWXYZ", "abcdefghijklmnopqrstuvwxyz")


def _ascii_lower(s: str) -> str:
    return s.translate(_ASCII_LOWER_TRANS)


def _px(v: float) -> float:
    """Convert a point value to px."""
    return v * _PT_TO_PX


def _fmt(v: float) -> str:
    """Format a float, stripping trailing zeros."""
    s = f"{v:.4f}"
    s = s.rstrip("0").rstrip(".")
    return "0" if s == "-0" else s


def fmt_matrix_entry(v: float) -> str:
    """Matrix-multiplier spelling rule (mirrors Rust ``fmt_matrix_entry`` and
    Swift ``fmtMatrixEntry``): no exponent notation, always one decimal point,
    shortest round-trip digit string, ``-0.0`` preserved.
    """
    v = float(v)
    if not math.isfinite(v):
        return _fmt(v)
    s = repr(v)
    if "e" not in s and "E" not in s:
        return s if "." in s else s + ".0"
    mantissa, exp_s = _ascii_lower(s).split("e", 1)
    exp = int(exp_s)
    neg = mantissa.startswith("-")
    if neg or mantissa.startswith("+"):
        mantissa = mantissa[1:]
    if "." in mantissa:
        int_digits, frac_digits = mantissa.split(".", 1)
    else:
        int_digits, frac_digits = mantissa, ""
    digits = int_digits + frac_digits
    point_at = len(int_digits) + exp
    if point_at <= 0:
        out = "0." + ("0" * (-point_at)) + digits
    elif point_at >= len(digits):
        out = digits + ("0" * (point_at - len(digits))) + ".0"
    else:
        out = digits[:point_at] + "." + digits[point_at:]
    return "-" + out if neg else out


def _fmt_full(v: float) -> str:
    """Full-precision f64 spelling matching Rust `f64::to_string()` and Swift
    `fmtFull` (FLOATSPELL: fixed notation, no exponent, no trailing `.0`)."""
    s = fmt_matrix_entry(v)
    return s[:-2] if s.endswith(".0") else s


def _color_str(c: Color) -> str:
    r_val, g_val, b_val, a_val = c.to_rgba()
    r = int(round(r_val * 255))
    g = int(round(g_val * 255))
    b = int(round(b_val * 255))
    if a_val < 1.0:
        fa = _fmt(a_val)
        if fa != "1":
            return f"rgba({r},{g},{b},{fa})"
    return f"rgb({r},{g},{b})"


def _has_fill_opacity(fill: Fill | None) -> bool:
    return fill is not None and fill.opacity < 1.0 and _fmt(fill.opacity) != "1"


def _fill_attrs(fill: Fill | None) -> str:
    if fill is None:
        return ' fill="none"'
    s = f' fill="{_color_str(fill.color)}"'
    if fill.opacity < 1.0:
        fo = _fmt(fill.opacity)
        if fo != "1":
            s += f' fill-opacity="{fo}"'
    return s


def _stroke_attrs(stroke: Stroke | None) -> str:
    if stroke is None:
        return ' stroke="none"'
    parts = [f' stroke="{_color_str(stroke.color)}"']
    parts.append(f' stroke-width="{_fmt(_px(stroke.width))}"')
    if stroke.linecap != LineCap.BUTT:
        parts.append(f' stroke-linecap="{stroke.linecap.value}"')
    if stroke.linejoin != LineJoin.MITER:
        parts.append(f' stroke-linejoin="{stroke.linejoin.value}"')
    if stroke.opacity < 1.0:
        so = _fmt(stroke.opacity)
        if so != "1":
            parts.append(f' stroke-opacity="{so}"')
    # Standard SVG presentation attributes. Dash lengths ride the same pt -> px
    # conversion as stroke-width; the miter limit is a ratio and is unitless.
    # SVG defaults an omitted stroke-miterlimit to 4 while this app defaults
    # strokes to 10, so stroke-miterlimit is always emitted explicitly (row 589):
    # Chrome and other viewers then keep our sharp corners (10), and a 4
    # imported from another program round-trips as 4 rather than hitting the
    # old-jas default (10). Mirrors the Rust `stroke_attrs`.
    if stroke.dash_pattern:
        parts.append(' stroke-dasharray="'
                     + ",".join(_fmt(_px(v)) for v in stroke.dash_pattern) + '"')
    if stroke.dash_offset != 0.0 and math.isfinite(stroke.dash_offset):
        doff = _fmt(_px(stroke.dash_offset))
        if doff not in ("0", "-0"):
            parts.append(f' stroke-dashoffset="{doff}"')
    parts.append(f' stroke-miterlimit="{_fmt(stroke.miter_limit)}"')
    # Workspace-private attribute — see DASH_ALIGN.md §Persistence.
    # Identity-omitted when False; round-trips through jas-authored
    # files; ignored on import from non-jas SVG.
    if stroke.dash_align_anchors:
        parts.append(' data-jas-dash-align-anchors="true"')
    # Arrowheads, in the jas: namespace, each left out at its default.
    if stroke.start_arrow != Arrowhead.NONE:
        parts.append(f' jas:start-arrow="{stroke.start_arrow.value}"')
    if stroke.end_arrow != Arrowhead.NONE:
        parts.append(f' jas:end-arrow="{stroke.end_arrow.value}"')
    if stroke.start_arrow_scale != 100.0:
        parts.append(f' jas:start-arrow-scale="{_fmt(stroke.start_arrow_scale)}"')
    if stroke.end_arrow_scale != 100.0:
        parts.append(f' jas:end-arrow-scale="{_fmt(stroke.end_arrow_scale)}"')
    if stroke.arrow_align == ArrowAlign.CENTER_AT_END:
        parts.append(' jas:arrow-align="center_at_end"')
    # SVG has no word for a stroke inside or outside its path.
    if stroke.align != StrokeAlign.CENTER:
        parts.append(f' jas:stroke-align="{stroke.align.value}"')
    return "".join(parts)


def _matrix_value(t: Transform) -> str:
    """Format a Transform in ``matrix(a,b,c,d,e,f)`` with full-precision
    multipliers (a..d) and 4dp px translations (e, f). Mirrors Rust
    ``matrix_value`` and Swift ``matrixValue``."""
    return (f"matrix({fmt_matrix_entry(t.a)},{fmt_matrix_entry(t.b)},"
            f"{fmt_matrix_entry(t.c)},{fmt_matrix_entry(t.d)},"
            f"{_fmt(_px(t.e))},{_fmt(_px(t.f))})")


def _transform_attr(t: Transform | None) -> str:
    if t is None:
        return ""
    # Scale the translation components to px
    return f' transform="{_matrix_value(t)}"'


def _instance_transform_attr(t: Transform | None) -> str:
    """Symbols P4 (SYMBOLS.md §4 / Fork F2): the instance transform rides
    ``data-jas-instance-transform`` (the render CTM rides the ``transform``
    attr). Same matrix format as ``_transform_attr``; emitted ONLY when set so
    existing <use> fixtures stay byte-identical."""
    if t is None:
        return ""
    return f' data-jas-instance-transform="{_matrix_value(t)}"'


def _opacity_attr(opacity: float) -> str:
    if opacity >= 1.0:
        return ""
    op = _fmt(opacity)
    return "" if op == "1" else f' opacity="{op}"'


def _name_attr(name: str | None) -> str:
    """User-visible element name → ``inkscape:label`` attribute. Reader
    accepts both this and a ``<title>`` child for cross-tool interop.
    """
    if not name:
        return ""
    return f' inkscape:label="{_escape_xml(name)}"'


def _id_lock_attrs(eid: str | None, locked: bool) -> str:
    """Stable element identity → standard SVG ``id`` attribute, then the
    workspace-private ``jas:locked`` flag. Each is emitted only when set, so
    an id-less unlocked element serializes byte-identically to before.

    ``locked`` is REQUIRED, not defaulted: every writer arm already calls this
    helper, so one signature makes each arm state the flag, and an arm that
    forgets it fails at the call instead of silently dropping the lock.
    Mirrors the Rust ``id_lock_attrs``.
    """
    out = f' id="{_escape_xml(eid)}"' if eid else ""
    if locked:
        out += ' jas:locked="true"'
    return out


def _container_blend_attrs(isolated_blending: bool, knockout_group: bool) -> str:
    """The Opacity panel's two page-level blending flags, as workspace-private
    attributes on a ``<g>``, each written only when true. There is no standard
    SVG attribute for either, and neither renderer honours them yet, so a
    ``jas:`` extension is the form that promises nothing it cannot keep.
    Mirrors the Rust ``container_blend_attrs``."""
    out = ""
    if isolated_blending:
        out += ' jas:isolated-blending="true"'
    if knockout_group:
        out += ' jas:knockout-group="true"'
    return out


def _layer_color_attr(color: str | None) -> str:
    """A layer's own colour (STATUS-jas row 53(b)) as ``jas:layer-color``,
    only when it has one. Other SVG editors ignore the attribute, so the
    colour survives a jas round trip and not a foreign save. Mirrors the
    Rust ``layer_color_attr``."""
    return f' jas:layer-color="{_escape_xml(color)}"' if color is not None else ""


# An attribute value is double-quoted, so double quotes must be escaped too.
# Carriage returns must be written as `&#13;`, because XML 1.0 §2.11 normalizes
# raw CR / CRLF to LF on read.
_QUOTE = {'"': "&quot;", "\r": "&#13;"}


def _link_to(target: str) -> str:
    """The `#id` of a saved link, such that :func:`_link_fragment_id` (and a
    browser) reads the id back: a `%` before two hex digits would be decoded,
    a CR is preserved as `&#13;` in `id="..."` (so `%0D` in the URL), and a
    space at the end would be trimmed. Every other id is written as it is.
    Mirrors Rust ``link_to``."""
    link = re.sub(r"%(?=[0-9A-Fa-f]{2})", "%25", target).replace("\r", "%0D")
    if link.endswith((" ", "\t", "\n")):
        link = link[:-1] + "%20"  # XML reads a tab or LF in an id as a space
    return "#" + _escape_xml(link)


def _svg_text_folds(s: str) -> bool:
    return (
        s.startswith(" ") or s.endswith(" ") or "  " in s
        or "\t" in s or "\n" in s or "\r" in s
    )


# Every character XML 1.0 has no way to say (section 2.2), not even by its number.
_NOT_XML = re.compile("[^\t\n\r\x20-\ud7ff\ue000-\ufffd\U00010000-\U0010ffff]")


def _escape_xml(s: str) -> str:
    """Escape XML special characters including double quotes, matching Rust
    ``escape_xml``. Used for every string emitted into XML by this serializer.
    A character no file can hold is left out: with it the saved drawing would
    not open again. The readers leave one out too, for the drawings saved so
    until 2026-12-24."""
    return _sax_escape(_NOT_XML.sub("", s), _QUOTE)


def _stroke_profile_attrs(width_points, stroke_brush: str | None,
                          stroke_brush_overrides: str | None) -> str:
    """A path's or line's stroke profile: ``jas:width-points`` as
    space-separated ``t,left,right`` triples through the ordinary coordinate
    format, then the brush slug and its per-instance overrides (a JSON object,
    so escaped). Each is omitted at its default; a Line has no brush, so its
    arm passes None for the pair. Mirrors the Rust ``stroke_profile_attrs``."""
    out = ""
    if width_points:
        triples = " ".join(f"{_fmt(w.t)},{_fmt(w.width_left)},{_fmt(w.width_right)}"
                           for w in width_points)
        out += f' jas:width-points="{triples}"'
    if stroke_brush:
        out += f' jas:stroke-brush="{_escape_xml(stroke_brush)}"'
    if stroke_brush_overrides:
        out += f' jas:stroke-brush-overrides="{_escape_xml(stroke_brush_overrides)}"'
    return out


def _tspan_stroke_attrs(stroke, parent_stroke: Stroke | None) -> str:
    """Emit per-tspan SVG stroke attributes (TSPAN.md):
    - ``"none"`` emits ``stroke="none"``.
    - A ``Stroke`` emits ``stroke="..."`` plus every other stroke property
      that differs from what the tspan would inherit (``parent_stroke`` when
      present, else SVG's initial values), even when the differing value is
      SVG's initial value (``stroke-dasharray="none"``, ``stroke-linecap="butt"``,
      ``stroke-opacity="1"``, etc.).
    """
    if stroke is None:
        return ""
    if stroke == "none":
        return ' stroke="none"'
    parts = [f' stroke="{_color_str(stroke.color)}"']

    def _op_str(op: float) -> str:
        if op < 1.0:
            s = _fmt(op)
            if s != "1":
                return s
        return "1"

    def _dash_str(pat: tuple[float, ...]) -> str:
        return ",".join(_fmt(_px(v)) for v in pat) if pat else "none"

    def _doff_str(v: float) -> str:
        if v != 0.0 and math.isfinite(v):
            s = _fmt(_px(v))
            if s not in ("0", "-0"):
                return s
        return "0"

    sw = _fmt(_px(stroke.width))
    inh_sw = _fmt(_px(parent_stroke.width)) if parent_stroke is not None else "1"
    if sw != inh_sw:
        parts.append(f' stroke-width="{sw}"')

    inh_lc = parent_stroke.linecap if parent_stroke is not None else LineCap.BUTT
    if stroke.linecap != inh_lc:
        parts.append(f' stroke-linecap="{stroke.linecap.value}"')

    inh_lj = parent_stroke.linejoin if parent_stroke is not None else LineJoin.MITER
    if stroke.linejoin != inh_lj:
        parts.append(f' stroke-linejoin="{stroke.linejoin.value}"')

    so = _op_str(stroke.opacity)
    inh_so = _op_str(parent_stroke.opacity) if parent_stroke is not None else "1"
    if so != inh_so:
        parts.append(f' stroke-opacity="{so}"')

    sd = _dash_str(stroke.dash_pattern)
    inh_sd = _dash_str(parent_stroke.dash_pattern) if parent_stroke is not None else "none"
    if sd != inh_sd:
        parts.append(f' stroke-dasharray="{sd}"')

    sdo = _doff_str(stroke.dash_offset)
    inh_sdo = _doff_str(parent_stroke.dash_offset) if parent_stroke is not None else "0"
    if sdo != inh_sdo:
        parts.append(f' stroke-dashoffset="{sdo}"')

    sm = _fmt(stroke.miter_limit)
    inh_sm = _fmt(parent_stroke.miter_limit) if parent_stroke is not None else "4"
    if parent_stroke is None or sm != inh_sm:
        parts.append(f' stroke-miterlimit="{sm}"')

    inh_daa = parent_stroke.dash_align_anchors if parent_stroke is not None else False
    if stroke.dash_align_anchors != inh_daa:
        parts.append(f' data-jas-dash-align-anchors="{"true" if stroke.dash_align_anchors else "false"}"')

    inh_al = parent_stroke.align if parent_stroke is not None else StrokeAlign.CENTER
    if stroke.align != inh_al:
        parts.append(f' jas:stroke-align="{stroke.align.value}"')

    return "".join(parts)


def _says_line_in_ranges(elem) -> bool:
    """Whether the line of a whole text is said round its ranges and not by the
    text (TSPAN.md): SVG draws a text's line under every letter, also under a
    range that says another or none. Mirrors the Rust ``says_line_in_ranges``."""
    return (elem.text_decoration not in ("none", "")
            and any(t.text_decoration is not None for t in elem.tspans))


def _join_ranges(elem, written: list[str]) -> str:
    """The ranges of ``elem`` as ``written``. Where its line is said in the
    ranges, each row of them that says none of its own is in one tspan with that
    line, which so keeps the text's colour. Mirrors the Rust ``join_ranges``."""
    if not _says_line_in_ranges(elem):
        return "".join(written)
    out = ""
    inside = False
    for t, w in zip(elem.tspans, written):
        if (t.text_decoration is None) != inside:
            inside = not inside
            out += (f'<tspan text-decoration="{_escape_xml(elem.text_decoration)}">' if inside
                    else "</tspan>")
        out += w
    return out + ("</tspan>" if inside else "")


def _tspan_svg(t, parent_translucent: bool = False, parent_stroke: Stroke | None = None) -> str:
    """Emit a single Tspan as an SVG ``<tspan ...>content</tspan>``.
    Only overridden attributes are emitted (inherited values are absent),
    except ``fill-opacity="1"`` when an opaque range sits inside a
    translucent ``<text>`` / ``<textPath>`` (TSPAN.md SVG serialization).
    """
    attrs = ""
    if t.fill is not None:
        if t.fill == "none":
            attrs += ' fill="none"'
        else:
            attrs += _fill_attrs(t.fill)
            if parent_translucent and not _has_fill_opacity(t.fill):
                attrs += ' fill-opacity="1"'
    if t.stroke is not None:
        attrs += _tspan_stroke_attrs(t.stroke, parent_stroke)
    if t.font_family is not None:
        attrs += f' font-family="{_escape_xml(_family_to_css(t.font_family))}"'
    if t.font_size is not None:
        attrs += f' font-size="{_fmt(_px(t.font_size))}"'
    if t.font_weight is not None:
        attrs += f' font-weight="{_escape_xml(t.font_weight)}"'
    if t.font_style is not None:
        attrs += f' font-style="{_escape_xml(t.font_style)}"'
    if t.text_decoration is not None:
        joined = " ".join(t.text_decoration) if t.text_decoration else "none"
        attrs += f' text-decoration="{_escape_xml(joined)}"'
    # Per-tspan rotation. Our model stores a single float per tspan,
    # so per-glyph varying rotations require each glyph to live in
    # its own tspan (enforced by the Touch Type tool). SVG's
    # multi-value ``rotate="a1 a2 …"`` is handled on the parse side
    # by splitting the tspan into one per glyph.
    if t.rotate is not None:
        attrs += f' rotate="{_fmt(t.rotate)}"'
    if t.baseline_shift is not None:
        attrs += f' baseline-shift="{_fmt(t.baseline_shift)}pt"'
    if t.dx is not None:
        attrs += f' dx="{_fmt(t.dx)}em"'
    if t.letter_spacing is not None:
        attrs += f' letter-spacing="{_fmt(t.letter_spacing)}em"'
    if t.line_height is not None:
        attrs += f' line-height="{_fmt(t.line_height)}"'
    if t.text_transform is not None:
        tt_val = t.text_transform if t.text_transform else "none"
        attrs += f' style="text-transform: {_escape_xml(tt_val)};"'
    for attr_name, val in (
        ("font-variant", t.font_variant),
        ("text-rendering", t.text_rendering),
        ("xml:lang", t.xml_lang),
        ("jas:style-name", t.style_name),
        ("jas:aa-mode", t.jas_aa_mode),
        ("jas:kerning-mode", t.jas_kerning_mode),
    ):
        if val is not None:
            attrs += f' {attr_name}="{_escape_xml(val)}"'
    if t.jas_fractional_widths is not None:
        attrs += f' jas:fractional-widths="{"true" if t.jas_fractional_widths else "false"}"'
    if t.jas_no_break is not None:
        attrs += f' jas:no-break="{"true" if t.jas_no_break else "false"}"'
    attrs += _transform_attr(t.transform)
    if t.jas_role is not None:
        attrs += f' jas:role="{_escape_xml(t.jas_role)}"'
    if t.jas_left_indent is not None:
        attrs += f' jas:left-indent="{_fmt(t.jas_left_indent)}"'
    if t.jas_right_indent is not None:
        attrs += f' jas:right-indent="{_fmt(t.jas_right_indent)}"'
    if t.jas_hyphenate is not None:
        attrs += f' jas:hyphenate="{"true" if t.jas_hyphenate else "false"}"'
    if t.jas_hanging_punctuation is not None:
        attrs += f' jas:hanging-punctuation="{"true" if t.jas_hanging_punctuation else "false"}"'
    if t.jas_list_style is not None:
        attrs += f' jas:list-style="{_escape_xml(t.jas_list_style)}"'
    # Phase 1b1 panel-surface remainder. text-align / text-align-last /
    # text-indent serialise as bare CSS-style attribute names; the
    # spacing pair is jas-namespaced.
    if t.text_align is not None:
        attrs += f' text-align="{_escape_xml(t.text_align)}"'
    if t.text_align_last is not None:
        attrs += f' text-align-last="{_escape_xml(t.text_align_last)}"'
    if t.text_indent is not None:
        attrs += f' text-indent="{_fmt(t.text_indent)}"'
    if t.jas_space_before is not None:
        attrs += f' jas:space-before="{_fmt(t.jas_space_before)}"'
    if t.jas_space_after is not None:
        attrs += f' jas:space-after="{_fmt(t.jas_space_after)}"'
    # Phase 1b2 / Phase 8 Justification dialog attrs.
    if t.jas_word_spacing_min is not None:
        attrs += f' jas:word-spacing-min="{_fmt(t.jas_word_spacing_min)}"'
    if t.jas_word_spacing_desired is not None:
        attrs += f' jas:word-spacing-desired="{_fmt(t.jas_word_spacing_desired)}"'
    if t.jas_word_spacing_max is not None:
        attrs += f' jas:word-spacing-max="{_fmt(t.jas_word_spacing_max)}"'
    if t.jas_letter_spacing_min is not None:
        attrs += f' jas:letter-spacing-min="{_fmt(t.jas_letter_spacing_min)}"'
    if t.jas_letter_spacing_desired is not None:
        attrs += f' jas:letter-spacing-desired="{_fmt(t.jas_letter_spacing_desired)}"'
    if t.jas_letter_spacing_max is not None:
        attrs += f' jas:letter-spacing-max="{_fmt(t.jas_letter_spacing_max)}"'
    if t.jas_glyph_scaling_min is not None:
        attrs += f' jas:glyph-scaling-min="{_fmt(t.jas_glyph_scaling_min)}"'
    if t.jas_glyph_scaling_desired is not None:
        attrs += f' jas:glyph-scaling-desired="{_fmt(t.jas_glyph_scaling_desired)}"'
    if t.jas_glyph_scaling_max is not None:
        attrs += f' jas:glyph-scaling-max="{_fmt(t.jas_glyph_scaling_max)}"'
    if t.jas_auto_leading is not None:
        attrs += f' jas:auto-leading="{_fmt(t.jas_auto_leading)}"'
    if t.jas_single_word_justify is not None:
        attrs += f' jas:single-word-justify="{_escape_xml(t.jas_single_word_justify)}"'
    if t.jas_hyphenate_min_word is not None:
        attrs += f' jas:hyphenate-min-word="{_fmt(t.jas_hyphenate_min_word)}"'
    if t.jas_hyphenate_min_before is not None:
        attrs += f' jas:hyphenate-min-before="{_fmt(t.jas_hyphenate_min_before)}"'
    if t.jas_hyphenate_min_after is not None:
        attrs += f' jas:hyphenate-min-after="{_fmt(t.jas_hyphenate_min_after)}"'
    if t.jas_hyphenate_limit is not None:
        attrs += f' jas:hyphenate-limit="{_fmt(t.jas_hyphenate_limit)}"'
    if t.jas_hyphenate_zone is not None:
        attrs += f' jas:hyphenate-zone="{_fmt(t.jas_hyphenate_zone)}"'
    if t.jas_hyphenate_bias is not None:
        attrs += f' jas:hyphenate-bias="{_fmt(t.jas_hyphenate_bias)}"'
    if t.jas_hyphenate_capitalized is not None:
        attrs += f' jas:hyphenate-capitalized="{"true" if t.jas_hyphenate_capitalized else "false"}"'
    return f"<tspan{attrs}>{_escape_xml(t.content)}</tspan>"


def _text_extra_attrs(elem) -> str:
    """Build the attribute-string fragment for the 11 Character-panel
    attributes on a ``<text>`` element. Emits each attribute only
    when non-empty (per CHARACTER.md's identity-omission rule).
    """
    def attr(name: str, v: str) -> str:
        return f' {name}="{_escape_xml(v)}"' if v else ""
    return "".join([
        attr("font-variant", elem.font_variant),
        attr("baseline-shift", elem.baseline_shift),
        attr("line-height", elem.line_height),
        attr("letter-spacing", elem.letter_spacing),
        attr("xml:lang", elem.xml_lang),
        attr("jas:aa-mode", elem.aa_mode),
        attr("rotate", elem.rotate),
        attr("horizontal-scale", elem.horizontal_scale),
        attr("vertical-scale", elem.vertical_scale),
        attr("jas:kerning-mode", elem.kerning),
    ])


def _path_data(commands: tuple[PathCommand, ...]) -> str:
    parts: list[str] = []
    for cmd in commands:
        match cmd:
            case MoveTo(x, y):
                parts.append(f"M{_fmt(_px(x))},{_fmt(_px(y))}")
            case LineTo(x, y):
                parts.append(f"L{_fmt(_px(x))},{_fmt(_px(y))}")
            case CurveTo(x1, y1, x2, y2, x, y):
                parts.append(f"C{_fmt(_px(x1))},{_fmt(_px(y1))} "
                             f"{_fmt(_px(x2))},{_fmt(_px(y2))} "
                             f"{_fmt(_px(x, ))},{_fmt(_px(y))}")
            case SmoothCurveTo(x2, y2, x, y):
                parts.append(f"S{_fmt(_px(x2))},{_fmt(_px(y2))} "
                             f"{_fmt(_px(x))},{_fmt(_px(y))}")
            case QuadTo(x1, y1, x, y):
                parts.append(f"Q{_fmt(_px(x1))},{_fmt(_px(y1))} "
                             f"{_fmt(_px(x))},{_fmt(_px(y))}")
            case SmoothQuadTo(x, y):
                parts.append(f"T{_fmt(_px(x))},{_fmt(_px(y))}")
            case ArcTo(rx, ry, rotation, large_arc, sweep, x, y):
                la = 1 if large_arc else 0
                sw = 1 if sweep else 0
                parts.append(f"A{_fmt(_px(rx))},{_fmt(_px(ry))} "
                             f"{_fmt(rotation)} {la},{sw} "
                             f"{_fmt(_px(x))},{_fmt(_px(y))}")
            case ClosePath():
                parts.append("Z")
    return " ".join(parts)


# What a file keeps of an element beyond its shape and its paint (the rule, and
# why, are in jas_dioxus's geometry/svg/kept.rs): how it blends and whether it
# is hidden, in SVG's own words where it has them, and the live elements it has
# no word for. The apps also put the shapes such an element draws inside its
# group, for other programs; this writer does not, and no reader reads them.

def _kept_attrs(elem: Element) -> str:
    visibility = getattr(elem, "visibility", Visibility.PREVIEW)
    if visibility == Visibility.INVISIBLE:
        return ' display="none"'
    return ' jas:visibility="outline"' if visibility == Visibility.OUTLINE else ""


def _say_blend(elem: Element, out: str, name_end: int) -> str:
    """``out``, its first tag blending/isolating as ``elem`` does: both have only
    a place in ``style``, after what is there."""
    mode = getattr(elem, "blend_mode", BlendMode.NORMAL)
    iso = bool(getattr(elem, "isolated_blending", False))
    parts: list[str] = []
    if mode != BlendMode.NORMAL:
        parts.append(f"mix-blend-mode: {mode.value.replace('_', '-')}")
    if iso:
        parts.append("isolation: isolate")
    if not parts:
        return out
    said = "; ".join(parts)
    style = re.search(r' style="[^"]*', out[:out.index(">")])
    if style:
        existing = style.group(0)[8:].rstrip()
        sep = " " if (not existing or existing.endswith(";")) else "; "
        return f"{out[:style.end()]}{sep}{said}{out[style.end():]}"
    return f'{out[:name_end]} style="{said}"{out[name_end:]}'


def _own_paint(elem: Element) -> str:
    """The paint a live element says on its own group, only what it has."""
    return ((_fill_attrs(elem.fill) if elem.fill is not None else "")
            + (_stroke_attrs(elem.stroke) if elem.stroke is not None else ""))


def _blend_mode(node: ET.Element) -> BlendMode:
    attr = _ascii_lower(_trim_svg_ws(node.get("mix-blend-mode") or ""))
    if attr:
        try:
            return BlendMode(attr.replace("-", "_"))
        except ValueError:
            return BlendMode.NORMAL
    said = re.search(r"mix-blend-mode[ \t\n\x0c\r]*:[ \t\n\x0c\r]*([a-z-]+)", node.get("style", ""), flags=re.IGNORECASE | re.ASCII)
    try:
        return BlendMode(_ascii_lower(said.group(1)).replace("-", "_")) if said else BlendMode.NORMAL
    except ValueError:
        return BlendMode.NORMAL


def _isolation_isolate(node: ET.Element) -> bool:
    attr = _ascii_lower(_trim_svg_ws(node.get("isolation") or ""))
    if attr:
        return attr == "isolate"
    said = re.search(
        r"(?:^|;)[ \t\n\x0c\r]*isolation[ \t\n\x0c\r]*:[ \t\n\x0c\r]*([a-z-]+)",
        node.get("style", ""),
        flags=re.IGNORECASE | re.ASCII,
    )
    return bool(said and _ascii_lower(said.group(1)) == "isolate")


def _visibility(node: ET.Element) -> Visibility:
    if _ascii_lower(_trim_svg_ws(node.get("display", ""))) == "none":
        return Visibility.INVISIBLE
    return Visibility.OUTLINE if _jas_get(node, "visibility") == "outline" else Visibility.PREVIEW


def _kept_live(node: ET.Element, **common) -> Element | None:
    """The live element a group says it is, or None for any other group."""
    from geometry import test_json

    def read(name):
        try:
            return json.loads(node.get(name) or "null")
        except ValueError:
            return None
    kind = node.get("data-jas-live")
    if kind == "reference" and node.get("data-jas-target") is not None:
        return ReferenceElem(
            target=node.get("data-jas-target"),
            instance_transform=_parse_matrix_attr(node, "data-jas-instance-transform"),
            fill=test_json._parse_fill(read("data-jas-own-fill")),
            stroke=test_json._parse_stroke(read("data-jas-own-stroke")), **common)
    if kind == "generated" and node.get("data-jas-concept") is not None:
        return GeneratedElem(concept_id=node.get("data-jas-concept"), params=read("data-jas-params") or {},
                             fill=_parse_fill(node), stroke=_parse_stroke(node), **common)
    # A file saved before 2026-12-18 holds no recipe, and no shape.
    if kind == "recorded" and node.get("data-jas-ops") is not None:
        return RecordedElem(ops=test_json.parse_ops(read("data-jas-ops")),
                            inputs=tuple(i for i in (node.get("data-jas-inputs") or "").split(",") if i),
                            fill=_parse_fill(node), stroke=_parse_stroke(node), **common)
    return None


_EXPORT_MASK_STATE: tuple[list[str], list[int]] | None = None
_IN_DRAWN_FALLBACK: bool = False


def _clear_ids(elem: Element) -> Element:
    """Return a copy of ``elem`` with ``id=None`` on itself and every owned part (including mask subtrees)."""
    kwargs: dict = {}
    if hasattr(elem, "id"):
        kwargs["id"] = None
    if isinstance(elem, (Group, Layer)):
        kwargs["children"] = tuple(_clear_ids(c) for c in elem.children)
    elif isinstance(elem, CompoundShape):
        kwargs["operands"] = tuple(_clear_ids(o) for o in elem.operands)
    elif isinstance(elem, TransformedElem):
        kwargs["child"] = _clear_ids(elem.child)
    mask = getattr(elem, "mask", None)
    if mask is not None:
        kwargs["mask"] = dataclasses.replace(mask, subtree=_clear_ids(mask.subtree))
    return dataclasses.replace(elem, **kwargs) if kwargs else elem


class _ExportOriginals:
    """Resolve target ids within a document during SVG export, guarding cycles."""

    def __init__(self, doc: Document):
        self._index: dict[str, Element] = {}
        self.inside: list[str] = []

        def index_elem(e: Element):
            eid = getattr(e, "id", None)
            if eid and eid not in self._index:
                self._index[eid] = e
            if hasattr(e, "children"):
                for c in e.children:
                    index_elem(c)
            if isinstance(e, TransformedElem):
                index_elem(e.child)

        for layer in doc.layers:
            index_elem(layer)
        for master in doc.symbols:
            index_elem(master)

    def resolve(self, target_id: str) -> Element | None:
        if target_id in self.inside:
            return None
        return self._index.get(target_id)

    def resolve_concept(self, _concept_id: str):
        return None


_EXPORT_ORIGINALS: _ExportOriginals | None = None


def _is_identity_transform(t: Transform) -> bool:
    return (
        abs(t.a - 1.0) < 1e-9
        and abs(t.b) < 1e-9
        and abs(t.c) < 1e-9
        and abs(t.d - 1.0) < 1e-9
        and abs(t.e) < 1e-9
        and abs(t.f) < 1e-9
    )


def _invert_svg_transform(t: Transform) -> Transform | None:
    det = t.a * t.d - t.b * t.c
    if abs(det) <= 1e-12:
        return None
    return Transform(
        a=t.d / det,
        b=-t.b / det,
        c=-t.c / det,
        d=t.a / det,
        e=(t.c * t.f - t.d * t.e) / det,
        f=(t.b * t.e - t.a * t.f) / det,
    )


def _transform_aabb(b: tuple[float, float, float, float], tf: Transform | None) -> tuple[float, float, float, float]:
    bx, by, bw, bh = b
    if tf is None:
        return (bx, by, max(bw, 0.0), max(bh, 0.0))
    corners = ((bx, by), (bx + bw, by), (bx, by + bh), (bx + bw, by + bh))
    xs = [tf.a * x + tf.c * y + tf.e for x, y in corners]
    ys = [tf.b * x + tf.d * y + tf.f for x, y in corners]
    x0, y0 = min(xs), min(ys)
    return (x0, y0, max(max(xs) - x0, 0.0), max(max(ys) - y0, 0.0))


def _union_bbox(
    acc: tuple[float, float, float, float] | None,
    b: tuple[float, float, float, float],
) -> tuple[float, float, float, float] | None:
    if not (b[2] > 0.0 and b[3] > 0.0):
        return acc
    if acc is None:
        return b
    x0 = min(acc[0], b[0])
    y0 = min(acc[1], b[1])
    x1 = max(acc[0] + acc[2], b[0] + b[2])
    y1 = max(acc[1] + acc[3], b[1] + b[3])
    return (x0, y0, x1 - x0, y1 - y0)


def _mask_stroke_pad(elem: Element) -> float:
    if isinstance(elem, (Rect, Ellipse, Polygon, Polyline)):
        st = getattr(elem, "stroke", None)
        return (st.width * 2.0) if st is not None else 0.0
    if isinstance(elem, (Group, Layer)):
        return max((_mask_stroke_pad(c) for c in elem.children), default=0.0)
    return 0.0


def _drawn_inside(elem: Element) -> Element:
    """What ``elem`` draws inside the ``<g>`` that wears its mask: a live copy its
    original and a scaled shape its child, which ``bounds`` alone does not follow."""
    if isinstance(elem, TransformedElem):
        from geometry.transformed import keeps_its_operation, map_element_geometry
        if elem.scale_strokes:
            return Group(children=(_drawn_under(elem.child),))
        if not keeps_its_operation(elem.child):
            return Group(children=(_drawn_under(map_element_geometry(elem.child, elem.matrix)),))
        return Group(children=(Group(children=(_drawn_under(elem.child),), transform=elem.matrix),))
    if isinstance(elem, ReferenceElem) and _EXPORT_ORIGINALS is not None:
        drawn = elem.drawn(_EXPORT_ORIGINALS)
        if drawn is None:
            return elem
        _EXPORT_ORIGINALS.inside.append(elem.target)
        try:
            return Group(children=(_drawn_under(drawn),))
        finally:
            _EXPORT_ORIGINALS.inside.pop()
    if isinstance(elem, (Group, Layer)):
        return dataclasses.replace(elem, children=tuple(_drawn_under(c) for c in elem.children))
    return elem


def _drawn_under(elem: Element) -> Element:
    """``_drawn_inside(elem)`` under the transform that its ``<g>`` wears."""
    inside = _drawn_inside(elem)
    if inside is elem or isinstance(elem, (Group, Layer)):
        return inside
    tf = elem.transform
    if isinstance(elem, TransformedElem) and elem.scale_strokes:
        tf = elem.matrix if tf is None else tf.multiply(elem.matrix)
    return dataclasses.replace(inside, transform=tf)


def _export_mask_attr(elem: Element) -> str:
    """Serialize ``elem.mask`` as ``<mask id="jas-mN" ...>`` in ``<defs>``
    during ``document_to_svg`` and return `` mask="url(#jas-mN)"`` (enabled)
    or `` jas:mask="url(#jas-mN)"`` (disabled). Row 607 PR A + row 564 PR B.
    Mirrors Rust ``export_mask_attr``."""
    mask = getattr(elem, "mask", None)
    if mask is None or _EXPORT_MASK_STATE is None:
        return ""
    defs_list, seq_box = _EXPORT_MASK_STATE
    seq_box[0] += 1
    seq = seq_box[0]
    mid = f"jas-m{seq}"

    own_tf = getattr(elem, "transform", None)
    # The `<g>` of an operation that scales strokes wears W·M, and its mask goes
    # by W alone, as the canvas paints it.
    under_matrix = isinstance(elem, TransformedElem) and elem.scale_strokes
    elem_tf = elem.matrix if under_matrix else own_tf
    if under_matrix and own_tf is not None:
        elem_tf = own_tf.multiply(elem.matrix)
    if mask.linked:
        undo_tf: Transform | None = _invert_svg_transform(elem.matrix) if under_matrix else None
        if undo_tf is not None and _is_identity_transform(undo_tf):
            undo_tf = None
    else:
        if elem_tf is not None:
            e_inv = _invert_svg_transform(elem_tf)
            if e_inv is None:
                raw: Transform | None = None
            elif mask.unlink_transform is not None:
                raw = e_inv.multiply(mask.unlink_transform)
            else:
                raw = e_inv
        else:
            raw = mask.unlink_transform
        undo_tf = None if (raw is None or _is_identity_transform(raw)) else raw

    seen = _drawn_inside(elem)
    ex, ey, ew, eh = _gradient_bbox(seen)
    pad = _mask_stroke_pad(seen)
    if pad > 0.0 and ew >= 0.0 and eh >= 0.0:
        ex -= pad
        ey -= pad
        ew += pad * 2.0
        eh += pad * 2.0

    sub_tf = getattr(mask.subtree, "transform", None)
    if undo_tf is not None and sub_tf is not None:
        sub_local_tf: Transform | None = undo_tf.multiply(sub_tf)
    else:
        sub_local_tf = undo_tf or sub_tf
    sub_bounds = mask.subtree.bounds()
    mask_local_box = _transform_aabb(sub_bounds, sub_local_tf)

    reveal_box_local: tuple[float, float, float, float] | None = None
    reveal_hole_xml: str | None = None
    if not mask.clip and not mask.invert:
        mask_xf = own_tf if mask.linked else mask.unlink_transform
        if mask_xf is not None and sub_tf is not None:
            parent_tf: Transform | None = mask_xf.multiply(sub_tf)
        else:
            parent_tf = mask_xf or sub_tf
        pbx, pby, pbw, pbh = _transform_aabb(sub_bounds, parent_tf)
        if pbw > 0.0 and pbh > 0.0:
            if elem_tf is not None:
                e_inv = _invert_svg_transform(elem_tf)
                if e_inv is not None:
                    corners = (
                        (pbx, pby),
                        (pbx + pbw, pby),
                        (pbx + pbw, pby + pbh),
                        (pbx, pby + pbh),
                    )
                    mapped = [
                        (e_inv.a * x + e_inv.c * y + e_inv.e, e_inv.b * x + e_inv.d * y + e_inv.f)
                        for x, y in corners
                    ]
                    min_x = min(p[0] for p in mapped)
                    min_y = min(p[1] for p in mapped)
                    max_x = max(p[0] for p in mapped)
                    max_y = max(p[1] for p in mapped)
                    reveal_box_local = (min_x, min_y, max(max_x - min_x, 0.0), max(max_y - min_y, 0.0))
                    if abs(elem_tf.b) < 1e-9 and abs(elem_tf.c) < 1e-9:
                        reveal_hole_xml = (
                            f'      <rect x="{_fmt(_px(min_x))}" y="{_fmt(_px(min_y))}"'
                            f' width="{_fmt(_px(max(max_x - min_x, 0.0)))}" height="{_fmt(_px(max(max_y - min_y, 0.0)))}"'
                            f' fill="rgb(0,0,0)" stroke="none" data-jas-mask-helper="bbox"/>'
                        )
                    else:
                        pts = " ".join(f"{_fmt(_px(x))},{_fmt(_px(y))}" for x, y in mapped)
                        reveal_hole_xml = (
                            f'      <polygon points="{pts}" fill="rgb(0,0,0)" stroke="none" data-jas-mask-helper="bbox"/>'
                        )
            else:
                reveal_box_local = (pbx, pby, pbw, pbh)
                reveal_hole_xml = (
                    f'      <rect x="{_fmt(_px(pbx))}" y="{_fmt(_px(pby))}"'
                    f' width="{_fmt(_px(pbw))}" height="{_fmt(_px(pbh))}"'
                    f' fill="rgb(0,0,0)" stroke="none" data-jas-mask-helper="bbox"/>'
                )

    acc = _union_bbox(None, (ex, ey, ew, eh))
    acc = _union_bbox(acc, mask_local_box)
    if reveal_box_local is not None:
        acc = _union_bbox(acc, reveal_box_local)
    ux, uy, uw, uh = acc if acc is not None else (0.0, 0.0, 1.0, 1.0)

    needs_filter = mask.invert or (not mask.clip)
    if not needs_filter and undo_tf is None:
        sub_indent = "      "
    elif needs_filter and undo_tf is not None:
        sub_indent = "          "
    else:
        sub_indent = "        "
    inner = _element_svg(mask.subtree, sub_indent)
    if undo_tf is not None:
        g_indent = "        " if needs_filter else "      "
        inner = (
            f'{g_indent}<g transform="{_matrix_value(undo_tf)}" data-jas-mask-helper="unlink">\n'
            f'{inner}\n'
            f'{g_indent}</g>'
        )

    filter_xml: str | None = None
    if needs_filter:
        fid = f"jas-mf{seq}"
        values = (
            "0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 1 0"
            if mask.invert
            else "0 0 0 0 1 0 0 0 0 1 0 0 0 0 1 0 0 0 1 0"
        )
        filter_xml = (
            f'    <filter id="{fid}" filterUnits="userSpaceOnUse"'
            f' x="{_fmt(_px(ux))}" y="{_fmt(_px(uy))}"'
            f' width="{_fmt(_px(uw))}" height="{_fmt(_px(uh))}"'
            f' color-interpolation-filters="sRGB">'
            f'<feColorMatrix type="matrix" values="{values}"/></filter>'
        )
        ground = (
            f'      <rect x="{_fmt(_px(ux))}" y="{_fmt(_px(uy))}"'
            f' width="{_fmt(_px(uw))}" height="{_fmt(_px(uh))}"'
            f' fill="rgb(255,255,255)" stroke="none" data-jas-mask-helper="ground"/>'
        )
        wrapped = (
            f'      <g filter="url(#{fid})" data-jas-mask-helper="subtree">\n'
            f'{inner}\n'
            f'      </g>'
        )
        body = f"{ground}\n{reveal_hole_xml}\n{wrapped}" if reveal_hole_xml else f"{ground}\n{wrapped}"
    else:
        body = inner

    flags = ""
    if not mask.clip:
        flags += ' jas:clip="false"'
    if mask.invert:
        flags += ' jas:invert="true"'
    if mask.disabled:
        flags += ' jas:disabled="true"'
    if not mask.linked:
        flags += ' jas:linked="false"'
    if mask.unlink_transform is not None:
        flags += f' jas:unlink-transform="{_matrix_value(mask.unlink_transform)}"'
    mask_xml = (
        f'    <mask id="{mid}" maskUnits="userSpaceOnUse" maskContentUnits="userSpaceOnUse"'
        f' x="{_fmt(_px(ux))}" y="{_fmt(_px(uy))}"'
        f' width="{_fmt(_px(uw))}" height="{_fmt(_px(uh))}"{flags}>\n'
        f'{body}\n'
        f'    </mask>'
    )
    if filter_xml is not None:
        defs_list.append(filter_xml)
    defs_list.append(mask_xml)
    return f' jas:mask="url(#{mid})"' if mask.disabled else f' mask="url(#{mid})"'


def element_svg(elem: Element, indent: str = "") -> str:
    """Public: Render a single element as an SVG fragment (recursive for groups/layers)."""
    return _element_svg(elem, indent)


def _gradient_attrs(elem: Element) -> str:
    """Serialize an element's gradients as `jas:fill-gradient` / `jas:stroke-gradient`
    (mirroring Rust `svg::gradient_attrs`)."""
    from geometry.test_json import gradient_json

    s = ""
    fg = getattr(elem, "fill_gradient", None)
    if fg is not None:
        s += f' jas:fill-gradient="{_escape_xml(gradient_json(fg))}"'
    sg = getattr(elem, "stroke_gradient", None)
    if sg is not None:
        s += f' jas:stroke-gradient="{_escape_xml(gradient_json(sg))}"'
    return s


def _element_svg(elem: Element, indent: str) -> str:
    mask_attr = _export_mask_attr(elem)
    out = _element_svg_body(elem, indent)
    attrs = _gradient_attrs(elem) + _kept_attrs(elem) + mask_attr
    if (
        not attrs
        and getattr(elem, "blend_mode", BlendMode.NORMAL) == BlendMode.NORMAL
        and not getattr(elem, "isolated_blending", False)
    ):
        return out
    # Right after the tag's name, where the apps put it.
    name_end = re.match(r"\s*<[A-Za-z0-9]+", out).end()
    out = _say_blend(elem, out, name_end)
    return f"{out[:name_end]}{attrs}{out[name_end:]}"


def _element_svg_body(elem: Element, indent: str) -> str:
    """Render an element as SVG XML."""
    match elem:
        case Line(x1=x1, y1=y1, x2=x2, y2=y2,
                  stroke=stroke, opacity=opacity, transform=transform,
                  name=name, id=eid):
            # A Line carries a width profile (the Width tool and the
            # eyedropper both write one) and no stroke brush, so the profile
            # helper is called with the brush pair absent.
            return (f'{indent}<line x1="{_fmt(_px(x1))}" y1="{_fmt(_px(y1))}"'
                    f' x2="{_fmt(_px(x2))}" y2="{_fmt(_px(y2))}"'
                    f'{_stroke_attrs(stroke)}'
                    f'{_opacity_attr(opacity)}{_transform_attr(transform)}'
                    f'{_id_lock_attrs(eid, elem.locked)}{_name_attr(name)}'
                    f'{_stroke_profile_attrs(elem.width_points, None, None)}/>')

        case Rect(x=x, y=y, width=w, height=h, rx=rx, ry=ry,
                  fill=fill, stroke=stroke, opacity=opacity, transform=transform,
                  name=name, id=eid):
            # Both or neither: a reader takes one alone for both.
            rx_text = _fmt(_px(rx))
            ry_text = _fmt(_px(ry))
            rxy = (
                f' rx="{rx_text}" ry="{ry_text}"'
                if rx_text != "0" or ry_text != "0"
                else ""
            )
            return (f'{indent}<rect x="{_fmt(_px(x))}" y="{_fmt(_px(y))}"'
                    f' width="{_fmt(_px(w))}" height="{_fmt(_px(h))}"'
                    f'{rxy}'
                    f'{_fill_attrs(fill)}{_stroke_attrs(stroke)}'
                    f'{_opacity_attr(opacity)}{_transform_attr(transform)}'
                    f'{_id_lock_attrs(eid, elem.locked)}{_name_attr(name)}/>')

        case Circle(cx=cx, cy=cy, r=r,
                    fill=fill, stroke=stroke, opacity=opacity, transform=transform,
                    name=name, id=eid):
            return (f'{indent}<circle cx="{_fmt(_px(cx))}" cy="{_fmt(_px(cy))}"'
                    f' r="{_fmt(_px(r))}"'
                    f'{_fill_attrs(fill)}{_stroke_attrs(stroke)}'
                    f'{_opacity_attr(opacity)}{_transform_attr(transform)}'
                    f'{_id_lock_attrs(eid, elem.locked)}{_name_attr(name)}/>')

        case Ellipse(cx=cx, cy=cy, rx=rx, ry=ry,
                     fill=fill, stroke=stroke, opacity=opacity, transform=transform,
                     name=name, id=eid):
            # ONE ROUND KIND: the tag is RE-DERIVED, not stored. Equal printed
            # radii emit <circle>, so a file's circles survive a round trip and
            # sub-4dp differences do not flip tags on the next save. The
            # mirror is a rewrite we accept: a deliberate <ellipse rx=5 ry=5>
            # comes back out as <circle>. The transform is not consulted.
            # Mirrors the Rust `element_svg` Ellipse arm.
            rx_text = _fmt(_px(rx))
            ry_text = _fmt(_px(ry))
            if rx_text == ry_text:
                return (f'{indent}<circle cx="{_fmt(_px(cx))}" cy="{_fmt(_px(cy))}"'
                        f' r="{rx_text}"'
                        f'{_fill_attrs(fill)}{_stroke_attrs(stroke)}'
                        f'{_opacity_attr(opacity)}{_transform_attr(transform)}'
                        f'{_id_lock_attrs(eid, elem.locked)}{_name_attr(name)}/>')
            return (f'{indent}<ellipse cx="{_fmt(_px(cx))}" cy="{_fmt(_px(cy))}"'
                    f' rx="{rx_text}" ry="{ry_text}"'
                    f'{_fill_attrs(fill)}{_stroke_attrs(stroke)}'
                    f'{_opacity_attr(opacity)}{_transform_attr(transform)}'
                    f'{_id_lock_attrs(eid, elem.locked)}{_name_attr(name)}/>')

        case Polyline(points=pts, fill=fill, stroke=stroke,
                      opacity=opacity, transform=transform,
                      name=name, id=eid):
            ps = " ".join(f"{_fmt(_px(x))},{_fmt(_px(y))}" for x, y in pts)
            return (f'{indent}<polyline points="{ps}"'
                    f'{_fill_attrs(fill)}{_stroke_attrs(stroke)}'
                    f'{_opacity_attr(opacity)}{_transform_attr(transform)}'
                    f'{_id_lock_attrs(eid, elem.locked)}{_name_attr(name)}/>')

        case Polygon(points=pts, fill=fill, stroke=stroke,
                     opacity=opacity, transform=transform,
                     name=name, id=eid):
            ps = " ".join(f"{_fmt(_px(x))},{_fmt(_px(y))}" for x, y in pts)
            return (f'{indent}<polygon points="{ps}"'
                    f'{_fill_attrs(fill)}{_stroke_attrs(stroke)}'
                    f'{_opacity_attr(opacity)}{_transform_attr(transform)}'
                    f'{_id_lock_attrs(eid, elem.locked)}{_name_attr(name)}/>')

        case Path(d=cmds, fill=fill, stroke=stroke,
                  opacity=opacity, transform=transform,
                  tool_origin=tool_origin,
                  name=name, id=eid):
            tool_origin_attr = (
                f' jas:tool-origin="{_escape_xml(tool_origin)}"'
                if tool_origin else ""
            )
            # `fill-rule` only when it is not the SVG default (nonzero).
            fr_attr = (' fill-rule="evenodd"'
                       if elem.fill_rule is FillRule.EVENODD else "")
            return (f'{indent}<path d="{_path_data(cmds)}"'
                    f'{_fill_attrs(fill)}{_stroke_attrs(stroke)}{fr_attr}'
                    f'{_opacity_attr(opacity)}{_transform_attr(transform)}'
                    f'{tool_origin_attr}'
                    f'{_id_lock_attrs(eid, elem.locked)}{_name_attr(name)}'
                    f'{_stroke_profile_attrs(elem.width_points, elem.stroke_brush, elem.stroke_brush_overrides)}/>')

        case TextPath():
            # Destructure via attribute access to avoid an even wider
            # match pattern now that Text/TextPath carry 11 extra
            # character-panel fields.
            elem_tp = elem
            offset_pct = _fmt(elem_tp.start_offset * 100)
            offset_attr = (f' startOffset="{offset_pct}%"'
                           if abs(elem_tp.start_offset) > 1e-12 and offset_pct not in ("0", "-0") else "")
            fw_attr = f' font-weight="{_escape_xml(elem_tp.font_weight)}"' if elem_tp.font_weight != "normal" else ""
            fst_attr = f' font-style="{_escape_xml(elem_tp.font_style)}"' if elem_tp.font_style != "normal" else ""
            td_attr = (f' text-decoration="{_escape_xml(elem_tp.text_decoration)}"'
                       if elem_tp.text_decoration not in ("none", "")
                       and not _says_line_in_ranges(elem_tp) else "")
            extra = _text_extra_attrs(elem_tp)
            tp_style = (
                f' style="text-transform: {_escape_xml(elem_tp.text_transform)};"'
                if elem_tp.text_transform else ""
            )
            anchor_attr = (
                f' text-anchor="{_escape_xml(elem_tp.text_anchor)}"'
                if elem_tp.text_anchor else ""
            )
            # Pre-Tspan-compatible emission: a single no-override tspan
            # round-trips as a flat <textPath>content</textPath> (no
            # <tspan> wrapper). Multi-tspan or any override carries
            # xml:space="preserve" so inter-tspan whitespace is byte-
            # stable across round-trips (TSPAN.md SVG serialization).
            tp_is_flat = len(elem_tp.tspans) == 1 and elem_tp.tspans[0].has_no_overrides()
            if tp_is_flat:
                tp_body = _escape_xml(elem_tp.content)
                tp_space = ' xml:space="preserve"' if _svg_text_folds(elem_tp.content) else ""
            else:
                parent_translucent = _has_fill_opacity(elem_tp.fill)
                tp_body = _join_ranges(elem_tp, [_tspan_svg(t, parent_translucent, elem_tp.stroke) for t in elem_tp.tspans])
                tp_space = ' xml:space="preserve"'
            return (f'{indent}<text'
                    f'{_fill_attrs(elem_tp.fill)}{_stroke_attrs(elem_tp.stroke)}'
                    f' font-family="{_escape_xml(_family_to_css(elem_tp.font_family))}"'
                    f' font-size="{_fmt(_px(elem_tp.font_size))}"'
                    f'{fw_attr}{fst_attr}{td_attr}{extra}{anchor_attr}{tp_style}'
                    f'{_opacity_attr(elem_tp.opacity)}{_transform_attr(elem_tp.transform)}'
                    f'{_id_lock_attrs(elem_tp.id, elem_tp.locked)}>'
                    f'<textPath path="{_path_data(elem_tp.d)}"{offset_attr}{tp_space}>'
                    f'{tp_body}</textPath></text>')

        case Text():
            # See TextPath: attribute-access destructure.
            elem_t = elem
            style_parts: list[str] = []
            if elem_t.width > 0 and elem_t.height > 0:
                style_parts.append(f'inline-size: {_fmt(_px(elem_t.width))}px; white-space: pre-wrap;')
            if elem_t.text_transform:
                style_parts.append(f'text-transform: {_escape_xml(elem_t.text_transform)};')
            area_attrs = f' style="{" ".join(style_parts)}"' if style_parts else ""
            if elem_t.width > 0 and elem_t.height > 0:
                area_attrs += f' jas:box-height="{_fmt(_px(elem_t.height))}"'
            fw_attr = f' font-weight="{_escape_xml(elem_t.font_weight)}"' if elem_t.font_weight != "normal" else ""
            fst_attr = f' font-style="{_escape_xml(elem_t.font_style)}"' if elem_t.font_style != "normal" else ""
            td_attr = (f' text-decoration="{_escape_xml(elem_t.text_decoration)}"'
                       if elem_t.text_decoration not in ("none", "")
                       and not _says_line_in_ranges(elem_t) else "")
            extra = _text_extra_attrs(elem_t)
            anchor_attr = (
                f' text-anchor="{_escape_xml(elem_t.text_anchor)}"'
                if elem_t.text_anchor else ""
            )
            # SVG `y` is the baseline of the first line; internally `y`
            # is the *top* of the layout box, so add the ascent (0.8 *
            # font_size, the same value `text_layout` uses).
            svg_y = elem_t.y + elem_t.font_size * 0.8
            is_flat = len(elem_t.tspans) == 1 and elem_t.tspans[0].has_no_overrides()
            if is_flat:
                body = _escape_xml(elem_t.content)
                space_attr = ' xml:space="preserve"' if _svg_text_folds(elem_t.content) else ""
            else:
                parent_translucent = _has_fill_opacity(elem_t.fill)
                body = _join_ranges(elem_t, [_tspan_svg(t, parent_translucent, elem_t.stroke) for t in elem_t.tspans])
                space_attr = ' xml:space="preserve"'
            return (f'{indent}<text x="{_fmt(_px(elem_t.x))}" y="{_fmt(_px(svg_y))}"'
                    f' font-family="{_escape_xml(_family_to_css(elem_t.font_family))}"'
                    f' font-size="{_fmt(_px(elem_t.font_size))}"'
                    f'{fw_attr}{fst_attr}{td_attr}{extra}{anchor_attr}'
                    f'{area_attrs}'
                    f'{_fill_attrs(elem_t.fill)}{_stroke_attrs(elem_t.stroke)}'
                    f'{_opacity_attr(elem_t.opacity)}{_transform_attr(elem_t.transform)}'
                    f'{_id_lock_attrs(elem_t.id, elem_t.locked)}{space_attr}>'
                    f'{body}</text>')

        case Layer(children=children, name=name, opacity=opacity,
                   transform=transform, id=eid):
            label = f' inkscape:label="{_escape_xml(name)}"' if name else ""
            lines = [f'{indent}<g inkscape:groupmode="layer"{label}{_opacity_attr(opacity)}{_transform_attr(transform)}{_id_lock_attrs(eid, elem.locked)}{_container_blend_attrs(elem.isolated_blending, elem.knockout_group)}{_layer_color_attr(elem.color)}>']
            for child in children:
                lines.append(_element_svg(child, indent + "  "))
            lines.append(f'{indent}</g>')
            return "\n".join(lines)

        case Group(children=children, opacity=opacity, transform=transform,
                   name=name, id=eid):
            lines = [f'{indent}<g{_id_lock_attrs(eid, elem.locked)}{_name_attr(name)}{_opacity_attr(opacity)}{_transform_attr(transform)}{_container_blend_attrs(elem.isolated_blending, elem.knockout_group)}>']
            for child in children:
                lines.append(_element_svg(child, indent + "  "))
            lines.append(f'{indent}</g>')
            return "\n".join(lines)

        # Live elements (Phase 2, REFERENCE_GRAPH.md): a CompoundShape is
        # a <g data-jas-live="compound_shape" data-jas-operation=...>
        # wrapping its operands; a reference is native SVG
        # <use href="#target">. Both carry their own id/opacity/transform.
        # Mirrors the Rust ``element_svg`` Live arm.
        case CompoundShape(operation=operation, operands=operands,
                           opacity=opacity, transform=transform, id=eid):
            attrs = (f'{_opacity_attr(opacity)}{_transform_attr(transform)}'
                     f'{_id_lock_attrs(eid, elem.locked)}{_name_attr(elem.name)}')
            # The wrapper's own paint (BOOLEAN.md: a compound "carries paint
            # of its own on the wrapper"), written only when present so an
            # unpainted compound's markup is unchanged, after the operation
            # as Rust and Swift place it.
            paint = ((_fill_attrs(elem.fill) if elem.fill is not None else '')
                     + (_stroke_attrs(elem.stroke) if elem.stroke is not None else ''))
            lines = [f'{indent}<g data-jas-live="compound_shape"'
                     f' data-jas-operation="{operation.value}"'
                     f' data-jas-schema="{COMPOUND_SCHEMA}"{paint}{attrs}>']
            for child in operands:
                lines.append(_element_svg(child, indent + "  "))
            lines.append(f'{indent}</g>')
            return "\n".join(lines)

        case ReferenceElem(target=target, opacity=opacity,
                           transform=transform, id=eid,
                           instance_transform=instance_transform):
            # A reference is native SVG <use href="#id"> when a `<use>` draws it
            # identically in foreign viewers: no own paint, no instance transform
            # (row 579), and original not hidden. Otherwise emit the SYMBOLS.md §5
            # `<g data-jas-live="reference">` group form holding the drawn child
            # (ids cleared) for foreign viewers.
            attrs = (f'{_opacity_attr(opacity)}{_transform_attr(transform)}'
                     f'{_id_lock_attrs(eid, elem.locked)}{_name_attr(elem.name)}')
            orig = _EXPORT_ORIGINALS.resolve(target) if _EXPORT_ORIGINALS is not None else None
            hidden_orig = (orig is not None and getattr(orig, "visibility", Visibility.PREVIEW) == Visibility.INVISIBLE)
            if elem.fill is not None or elem.stroke is not None or instance_transform is not None or hidden_orig:
                from geometry import test_json
                own = "".join(
                    f' data-jas-own-{key}="{_escape_xml(value)}"' for key, value in (
                        ("fill", elem.fill and test_json._fill_json(elem.fill)),
                        ("stroke", elem.stroke and test_json._stroke_json(elem.stroke))) if value)
                head = (f'{indent}<g data-jas-live="reference" data-jas-target="{_escape_xml(target)}"'
                        f'{own}{_instance_transform_attr(instance_transform)}{attrs}>')
                drawn = elem.drawn(_EXPORT_ORIGINALS) if _EXPORT_ORIGINALS is not None else None
                if drawn is not None:
                    _EXPORT_ORIGINALS.inside.append(target)
                    try:
                        child_svg = _element_svg(clear_ids(drawn), indent + "  ")
                    finally:
                        _EXPORT_ORIGINALS.inside.pop()
                    return f'{head}\n{child_svg}\n{indent}</g>'
                return f'{head}</g>'
            return f'{indent}<use href="{_link_to(target)}"{attrs}/>'

        case RecordedElem(inputs=inputs, opacity=opacity,
                          transform=transform, id=eid):
            from geometry import test_json
            attrs = (f'{_opacity_attr(opacity)}{_transform_attr(transform)}'
                     f'{_id_lock_attrs(eid, elem.locked)}{_name_attr(elem.name)}')
            return (f'{indent}<g data-jas-live="recorded"'
                    f' data-jas-inputs="{_escape_xml(",".join(inputs))}"'
                    f' data-jas-ops="{_escape_xml(test_json.ops_json(elem.ops))}"'
                    f'{_own_paint(elem)}{attrs}></g>')

        case GeneratedElem(concept_id=concept_id, params=params,
                           opacity=opacity, transform=transform, id=eid):
            from geometry import test_json
            attrs = (f'{_opacity_attr(opacity)}{_transform_attr(transform)}'
                     f'{_id_lock_attrs(eid, elem.locked)}{_name_attr(elem.name)}')
            return (f'{indent}<g data-jas-live="generated"'
                    f' data-jas-concept="{_escape_xml(concept_id)}"'
                    f' data-jas-params="{_escape_xml(test_json._canonical_value(params))}"'
                    f'{_own_paint(elem)}{attrs}></g>')

        case TransformedElem(child=child, matrix=matrix,
                             scale_strokes=scale_strokes, opacity=opacity,
                             transform=transform, id=eid, name=name):
            if not scale_strokes:
                # Row 594: Scale Strokes OFF writes the drawn (mapped) geometry
                # for foreign viewers with ONLY `transform` (W) on `<g>` (never
                # M), and keeps `child` hidden in
                # `<g display="none" data-jas-transformed-source="true">`.
                global _IN_DRAWN_FALLBACK
                from geometry.transformed import keeps_its_operation, map_element_geometry
                attrs = (f'{_opacity_attr(opacity)}{_transform_attr(transform)}'
                         f'{_id_lock_attrs(eid, elem.locked)}{_name_attr(name)}')
                drawn_indent = indent + "  "

                def _emit_drawn() -> str | None:
                    global _IN_DRAWN_FALLBACK
                    if isinstance(child, ReferenceElem):
                        original = child.drawn(_EXPORT_ORIGINALS) if _EXPORT_ORIGINALS is not None else None
                        if original is None:
                            return None
                        there = Group(
                            children=(original,),
                            opacity=child.opacity,
                            transform=child.transform,
                            locked=child.locked,
                            visibility=child.visibility,
                            blend_mode=child.blend_mode,
                            mask=child.mask,
                            name=child.name,
                            id=child.id,
                        )
                        mapped = _clear_ids(map_element_geometry(there, matrix))
                        prev = _IN_DRAWN_FALLBACK
                        _IN_DRAWN_FALLBACK = True
                        _EXPORT_ORIGINALS.inside.append(child.target)
                        try:
                            return _element_svg(mapped, drawn_indent)
                        finally:
                            _EXPORT_ORIGINALS.inside.pop()
                            _IN_DRAWN_FALLBACK = prev
                    if keeps_its_operation(child):
                        return None
                    prev = _IN_DRAWN_FALLBACK
                    _IN_DRAWN_FALLBACK = True
                    try:
                        mapped = _clear_ids(map_element_geometry(child, matrix))
                        return _element_svg(mapped, drawn_indent)
                    finally:
                        _IN_DRAWN_FALLBACK = prev

                if _IN_DRAWN_FALLBACK:
                    d = _emit_drawn()
                    if d is not None:
                        return f'{indent}<g{attrs}>\n{d}\n{indent}</g>'
                    return f'{indent}<g{attrs}></g>'

                own_attr = (
                    f' data-jas-own-transform="{_matrix_value(transform)}"'
                    if transform is not None else ""
                )
                lines = [
                    f'{indent}<g data-jas-live="transformed"'
                    f' data-jas-scale-strokes="false"'
                    f' data-jas-matrix="{_matrix_value(matrix)}"'
                    f'{own_attr}{attrs}>'
                ]
                d = _emit_drawn()
                if d is not None:
                    lines.append(d)
                lines.append(f'{drawn_indent}<g display="none" data-jas-transformed-source="true">')
                lines.append(_element_svg(child, indent + "    "))
                lines.append(f'{drawn_indent}</g>')
                lines.append(f'{indent}</g>')
                return "\n".join(lines)

            # Mirrors Rust `element_svg`'s Transformed ON arm: `data-jas-matrix`
            # (M, always) and `data-jas-own-transform` (W, only when set),
            # beside a `transform` of W·M for foreign viewers.
            outer = transform.multiply(matrix) if transform is not None else matrix
            own_attr = (
                f' data-jas-own-transform="{_matrix_value(transform)}"'
                if transform is not None else ""
            )
            attrs = (f'{_opacity_attr(opacity)}{_transform_attr(outer)}'
                     f'{_id_lock_attrs(eid, elem.locked)}{_name_attr(name)}')
            lines = [
                f'{indent}<g data-jas-live="transformed"'
                f' data-jas-scale-strokes="true"'
                f' data-jas-matrix="{_matrix_value(matrix)}"'
                f'{own_attr}{attrs}>',
                _element_svg(child, indent + "  "),
                f'{indent}</g>',
            ]
            return "\n".join(lines)

    return ""


# Marks-and-Bleed + DocumentSetup SVG persistence (PRINT.md §Phase 2).
# Stored as <jas:document-setup> and <jas:print-preferences> children
# of <sodipodi:namedview>. Bleed values are written as raw point
# values (no px conversion) to keep the on-disk numbers intelligible
# and stable across viewports — they're print-domain quantities, not
# canvas geometry.

_SODIPODI_NS = "http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd"
_JAS_NS = "urn:jas:1"


def _bool_str(b: bool) -> str:
    return "true" if b else "false"


def _color_management_to_xml(c, indent: str) -> str:
    return (
        f'{indent}<jas:color-management'
        f' document-profile="{_escape_xml(c.document_profile)}"'
        f' color-handling="{c.color_handling.value}"'
        f' printer-profile="{_escape_xml(c.printer_profile)}"'
        f' rendering-intent="{c.rendering_intent.value}"'
        f' preserve-rgb-numbers="{_bool_str(c.preserve_rgb_numbers)}"'
        f'/>'
    )


def _graphics_to_xml(g, indent: str) -> str:
    return (
        f'{indent}<jas:graphics'
        f' flatness="{_fmt(g.flatness)}"'
        f' font-download="{g.font_download.value}"'
        f' postscript-level="{g.postscript_level.value}"'
        f' data-format="{g.data_format.value}"'
        f' compatible-gradient-printing="{_bool_str(g.compatible_gradient_printing)}"'
        f' raster-effects-resolution="{_fmt(g.raster_effects_resolution)}"'
        f'/>'
    )


def _ink_override_to_xml(ink, indent: str) -> str:
    return (
        f'{indent}<jas:ink'
        f' name="{_escape_xml(ink.name)}"'
        f' print="{_bool_str(ink.print)}"'
        f' frequency="{_fmt(ink.frequency)}"'
        f' angle="{_fmt(ink.angle)}"'
        f' dot-shape="{ink.dot_shape.value}"'
        f'/>'
    )


def _output_to_xml(o, indent: str) -> str:
    inner = indent + "  "
    header = (
        f'{indent}<jas:output'
        f' mode="{o.mode.value}"'
        f' emulsion="{o.emulsion.value}"'
        f' image-polarity="{o.image_polarity.value}"'
        f' printer-resolution="{_escape_xml(o.printer_resolution)}"'
        f' convert-spot-to-process="{_bool_str(o.convert_spot_to_process)}"'
        f' overprint-black="{_bool_str(o.overprint_black)}"'
        f'>'
    )
    inks = "\n".join(_ink_override_to_xml(i, inner) for i in o.inks)
    return f"{header}\n{inks}\n{indent}</jas:output>"


def _advanced_to_xml(a, indent: str) -> str:
    return (
        f'{indent}<jas:advanced'
        f' print-as-bitmap="{_bool_str(a.print_as_bitmap)}"'
        f' overprint-flattener-preset="{a.overprint_flattener_preset.value}"'
        f'/>'
    )


def _document_setup_to_xml(s, indent: str) -> str:
    # The page flags (OPACITY.md §Page-level items) are written only when true,
    # so every document written before they existed keeps its bytes.
    page = (
        (' page-isolated-blending="true"' if s.page_isolated_blending else "")
        + (' page-knockout-group="true"' if s.page_knockout_group else "")
    )
    return (
        f'{indent}<jas:document-setup'
        f' bleed-top="{_fmt(s.bleed_top)}"'
        f' bleed-right="{_fmt(s.bleed_right)}"'
        f' bleed-bottom="{_fmt(s.bleed_bottom)}"'
        f' bleed-left="{_fmt(s.bleed_left)}"'
        f' bleed-uniform="{_bool_str(s.bleed_uniform)}"'
        f' show-images-outline="{_bool_str(s.show_images_outline)}"'
        f' highlight-substituted-glyphs="{_bool_str(s.highlight_substituted_glyphs)}"'
        f' grid-size="{_fmt(s.grid_size)}"'
        f' grid-color="{_escape_xml(s.grid_color)}"'
        f' paper-color="{_escape_xml(s.paper_color)}"'
        f' simulate-colored-paper="{_bool_str(s.simulate_colored_paper)}"'
        f' transparency-flattener-preset="{s.transparency_flattener_preset.value}"'
        f' discard-white-overprint="{_bool_str(s.discard_white_overprint)}"'
        f'{page}'
        f'/>'
    )


def _marks_and_bleed_to_xml(m, indent: str) -> str:
    return (
        f'{indent}<jas:marks-and-bleed'
        f' all-printer-marks="{_bool_str(m.all_printer_marks)}"'
        f' trim-marks="{_bool_str(m.trim_marks)}"'
        f' registration-marks="{_bool_str(m.registration_marks)}"'
        f' color-bars="{_bool_str(m.color_bars)}"'
        f' page-information="{_bool_str(m.page_information)}"'
        f' printer-mark-type="{m.printer_mark_type.value}"'
        f' trim-mark-weight="{_fmt(m.trim_mark_weight)}"'
        f' mark-offset="{_fmt(m.mark_offset)}"'
        f' use-document-bleed="{_bool_str(m.use_document_bleed)}"'
        f' bleed-top="{_fmt(m.bleed_top)}"'
        f' bleed-right="{_fmt(m.bleed_right)}"'
        f' bleed-bottom="{_fmt(m.bleed_bottom)}"'
        f' bleed-left="{_fmt(m.bleed_left)}"'
        f'/>'
    )


def _print_preferences_to_xml(p, indent: str) -> str:
    inner = indent + "  "
    parts = [
        f'{indent}<jas:print-preferences',
        f' preset-name="{_escape_xml(p.preset_name)}"',
        f' copies="{p.copies}"',
        f' collate="{_bool_str(p.collate)}"',
        f' reverse-order="{_bool_str(p.reverse_order)}"',
        f' artboard-range-mode="{p.artboard_range_mode.value}"',
        f' artboard-range="{_escape_xml(p.artboard_range)}"',
        f' ignore-artboards="{_bool_str(p.ignore_artboards)}"',
        f' skip-blank-artboards="{_bool_str(p.skip_blank_artboards)}"',
        f' media-size="{p.media_size.value}"',
        f' media-width="{_fmt(p.media_width)}"',
        f' media-height="{_fmt(p.media_height)}"',
        f' orientation="{p.orientation.value}"',
        f' auto-rotate="{_bool_str(p.auto_rotate)}"',
        f' transverse="{_bool_str(p.transverse)}"',
        f' print-layers="{p.print_layers.value}"',
        f' placement-x="{_fmt(p.placement_x)}"',
        f' placement-y="{_fmt(p.placement_y)}"',
        f' scaling-mode="{p.scaling_mode.value}"',
        f' custom-scale="{_fmt(p.custom_scale)}"',
        f' tile-overlap-h="{_fmt(p.tile_overlap_h)}"',
        f' tile-overlap-v="{_fmt(p.tile_overlap_v)}"',
        f' tile-range="{_escape_xml(p.tile_range)}"',
    ]
    header = "".join(parts)
    if p.printer_name is not None:
        header += f' printer-name="{_escape_xml(p.printer_name)}"'
    return (
        f'{header}>\n'
        f'{_marks_and_bleed_to_xml(p.marks_and_bleed, inner)}\n'
        f'{_output_to_xml(p.output, inner)}\n'
        f'{_graphics_to_xml(p.graphics, inner)}\n'
        f'{_color_management_to_xml(p.color_management, inner)}\n'
        f'{_advanced_to_xml(p.advanced, inner)}\n'
        f'{indent}</jas:print-preferences>'
    )


def _q_pt(v: float) -> float:
    """Quantize a pt coordinate through the 4dp px writer spelling so
    ``document_to_svg``'s root ``viewBox`` reflects the saved geometry and
    ``save2 == save1``."""
    if not math.isfinite(v):
        return v
    return float(_fmt(_px(v))) * _PX_TO_PT


def _q_transform(t: Transform | None) -> Transform | None:
    if t is None:
        return None
    return Transform(t.a, t.b, t.c, t.d, _q_pt(t.e), _q_pt(t.f))


def _q_stroke(s: Stroke | None) -> Stroke | None:
    if s is None:
        return None
    return dataclasses.replace(s, width=_q_pt(s.width))


def _q_path_cmds(cmds: tuple) -> tuple:
    out = []
    for c in cmds:
        match c:
            case MoveTo(x=x, y=y):
                out.append(MoveTo(_q_pt(x), _q_pt(y)))
            case LineTo(x=x, y=y):
                out.append(LineTo(_q_pt(x), _q_pt(y)))
            case CurveTo(x1=x1, y1=y1, x2=x2, y2=y2, x=x, y=y):
                out.append(CurveTo(_q_pt(x1), _q_pt(y1), _q_pt(x2), _q_pt(y2), _q_pt(x), _q_pt(y)))
            case SmoothCurveTo(x2=x2, y2=y2, x=x, y=y):
                out.append(SmoothCurveTo(_q_pt(x2), _q_pt(y2), _q_pt(x), _q_pt(y)))
            case QuadTo(x1=x1, y1=y1, x=x, y=y):
                out.append(QuadTo(_q_pt(x1), _q_pt(y1), _q_pt(x), _q_pt(y)))
            case SmoothQuadTo(x=x, y=y):
                out.append(SmoothQuadTo(_q_pt(x), _q_pt(y)))
            case ArcTo(rx=rx, ry=ry, x_rotation=rot, large_arc=la, sweep=sw, x=x, y=y):
                qrot = float(_fmt(rot)) if math.isfinite(rot) else rot
                out.append(ArcTo(_q_pt(rx), _q_pt(ry), qrot, la, sw, _q_pt(x), _q_pt(y)))
            case _:
                out.append(c)
    return tuple(out)


def _quantize_elem_for_svg_bounds(root):
    """Iteratively quantize 4dp-serialized geometry fields of an element tree."""
    stack: list = [("visit", root)]
    done: list = []
    while stack:
        tag, node = stack.pop()
        if tag == "visit":
            match node:
                case Layer(children=ch) | Group(children=ch):
                    stack.append(("rebuild_children", (node, len(ch))))
                    for child in reversed(ch):
                        stack.append(("visit", child))
                case CompoundShape(operands=ops):
                    stack.append(("rebuild_operands", (node, len(ops))))
                    for op in reversed(ops):
                        stack.append(("visit", op))
                case TransformedElem(child=ch):
                    stack.append(("rebuild_transformed", node))
                    stack.append(("visit", ch))
                case Line(x1=x1, y1=y1, x2=x2, y2=y2, stroke=st, transform=tr):
                    done.append(dataclasses.replace(
                        node, x1=_q_pt(x1), y1=_q_pt(y1), x2=_q_pt(x2), y2=_q_pt(y2),
                        stroke=_q_stroke(st), transform=_q_transform(tr)))
                case Rect(x=x, y=y, width=w, height=h, rx=rx, ry=ry, stroke=st, transform=tr):
                    done.append(dataclasses.replace(
                        node, x=_q_pt(x), y=_q_pt(y), width=_q_pt(w), height=_q_pt(h),
                        rx=_q_pt(rx), ry=_q_pt(ry),
                        stroke=_q_stroke(st), transform=_q_transform(tr)))
                case Circle(cx=cx, cy=cy, r=r, stroke=st, transform=tr):
                    done.append(dataclasses.replace(
                        node, cx=_q_pt(cx), cy=_q_pt(cy), r=_q_pt(r),
                        stroke=_q_stroke(st), transform=_q_transform(tr)))
                case Ellipse(cx=cx, cy=cy, rx=rx, ry=ry, stroke=st, transform=tr):
                    done.append(dataclasses.replace(
                        node, cx=_q_pt(cx), cy=_q_pt(cy), rx=_q_pt(rx), ry=_q_pt(ry),
                        stroke=_q_stroke(st), transform=_q_transform(tr)))
                case Polyline(points=pts, stroke=st, transform=tr) | Polygon(points=pts, stroke=st, transform=tr):
                    qpts = tuple((_q_pt(px_), _q_pt(py_)) for px_, py_ in pts)
                    done.append(dataclasses.replace(
                        node, points=qpts, stroke=_q_stroke(st), transform=_q_transform(tr)))
                case Path(d=cmds, stroke=st, transform=tr):
                    done.append(dataclasses.replace(
                        node, d=_q_path_cmds(cmds), stroke=_q_stroke(st), transform=_q_transform(tr)))
                case Text(x=x, y=y, font_size=fs, tspans=tspans, stroke=st, transform=tr):
                    qtspans = tuple(
                        dataclasses.replace(ts, font_size=_q_pt(ts.font_size))
                        if ts.font_size is not None else ts
                        for ts in tspans
                    )
                    q_fs = _q_pt(fs)
                    q_y = _q_pt(y + fs * 0.8) - q_fs * 0.8
                    qw = _q_pt(node.width) if node.width is not None else None
                    done.append(dataclasses.replace(
                        node, x=_q_pt(x), y=q_y, font_size=q_fs,
                        width=qw, tspans=qtspans, stroke=_q_stroke(st), transform=_q_transform(tr)))
                case TextPath(d=cmds, font_size=fs, tspans=tspans, stroke=st, transform=tr):
                    qtspans = tuple(
                        dataclasses.replace(ts, font_size=_q_pt(ts.font_size))
                        if ts.font_size is not None else ts
                        for ts in tspans
                    )
                    done.append(dataclasses.replace(
                        node, d=_q_path_cmds(cmds), font_size=_q_pt(fs),
                        tspans=qtspans, stroke=_q_stroke(st), transform=_q_transform(tr)))
                case ReferenceElem(transform=tr, instance_transform=itr):
                    done.append(dataclasses.replace(
                        node, transform=_q_transform(tr), instance_transform=_q_transform(itr)))
                case _:
                    done.append(node)
        elif tag == "rebuild_children":
            orig, count = node
            new_ch = tuple(done[-count:]) if count else ()
            if count:
                del done[-count:]
            done.append(dataclasses.replace(orig, children=new_ch, transform=_q_transform(orig.transform)))
        elif tag == "rebuild_operands":
            orig, count = node
            new_ops = tuple(done[-count:]) if count else ()
            if count:
                del done[-count:]
            done.append(dataclasses.replace(orig, operands=new_ops, transform=_q_transform(orig.transform)))
        elif tag == "rebuild_transformed":
            new_ch = done.pop()
            done.append(dataclasses.replace(
                node, child=new_ch, matrix=_q_transform(node.matrix),
                transform=_q_transform(node.transform)))
    return done[0]


def _quantize_doc_for_svg_bounds(doc: Document) -> Document:
    layers = tuple(_quantize_elem_for_svg_bounds(l) for l in doc.layers)
    symbols = tuple(_quantize_elem_for_svg_bounds(m) for m in doc.symbols) if doc.symbols else doc.symbols
    return dataclasses.replace(doc, layers=layers, symbols=symbols)


def document_to_svg(doc: Document) -> str:
    """Convert a Document to an SVG string."""
    from document.document_setup import DocumentSetup
    from document.print_preferences import PrintPreferences

    bx, by, bw, bh = _quantize_doc_for_svg_bounds(doc).bounds()
    vb = (f"{_fmt(_px(bx))} {_fmt(_px(by))} "
          f"{_fmt(_px(bw))} {_fmt(_px(bh))}")
    setup_default = doc.document_setup == DocumentSetup()
    prefs_default = doc.print_preferences == PrintPreferences()
    needs_namedview = (not setup_default) or (not prefs_default)
    # The body is built first so the root can declare xmlns:jas whenever ANY
    # jas:-prefixed attribute is in it, not only when the namedview is.
    # `jas:tool-origin` is written by the <path> arm, and the parser rejects
    # the WHOLE DOCUMENT on an undeclared prefix, so a Blob Brush stroke in an
    # otherwise default document used to come back empty. Matching the prefix
    # itself keeps the next jas: attribute from reopening the hole; the
    # leading space anchors it to an attribute position. Plain documents stay
    # byte-identical. Mirrors JasSwift's `documentToSvg`.
    body: list[str] = []
    # Symbols (master store, SYMBOLS.md §5 / Fork S3): masters serialize
    # inside a single <defs> block (each as its normal element SVG, carrying
    # its id), placed before the layer content so the standard SVG
    # non-rendered-definition mechanism applies. Emitted only when the store
    # is non-empty (so existing fixtures stay byte-identical), sorted by id
    # (the §2 deterministic-order rule). Instances ride the existing
    # <use href="#id"> path in the layer tree. On import, <defs> children
    # become doc.symbols (see svg_to_document).
    global _EXPORT_MASK_STATE, _EXPORT_ORIGINALS
    prev_export_masks = _EXPORT_MASK_STATE
    prev_originals = _EXPORT_ORIGINALS
    mask_defs: list[str] = []
    _EXPORT_MASK_STATE = (mask_defs, [0])
    _EXPORT_ORIGINALS = _ExportOriginals(doc)
    try:
        if doc.symbols:
            sorted_masters = sorted(
                doc.symbols, key=lambda m: getattr(m, "id", None) or "")
            body.append("  <defs>")
            for master in sorted_masters:
                body.append(_element_svg(master, "    "))
            body.append("  </defs>")
        at = len(body)
        for layer in doc.layers:
            body.append(_element_svg(layer, "  "))
        if mask_defs:
            body[at:at] = ["  <defs>"] + mask_defs + ["  </defs>"]
    finally:
        _EXPORT_MASK_STATE = prev_export_masks
        _EXPORT_ORIGINALS = prev_originals
    needs_jas_ns = needs_namedview or any(" jas:" in b for b in body)
    ns_attrs = (
        f'xmlns="http://www.w3.org/2000/svg"'
        f' xmlns:inkscape="{_INKSCAPE_NS}"'
    )
    if needs_namedview:
        ns_attrs += f' xmlns:sodipodi="{_SODIPODI_NS}"'
    if needs_jas_ns:
        ns_attrs += f' xmlns:jas="{_JAS_NS}"'
    lines = [
        '<?xml version="1.0" encoding="UTF-8"?>',
        f'<svg {ns_attrs}'
        f' viewBox="{vb}"'
        f' width="{_fmt(_px(bw))}" height="{_fmt(_px(bh))}">',
    ]
    if needs_namedview:
        lines.append('  <sodipodi:namedview id="namedview1">')
        if not setup_default:
            lines.append(_document_setup_to_xml(doc.document_setup, "    "))
        if not prefs_default:
            lines.append(_print_preferences_to_xml(doc.print_preferences, "    "))
        lines.append('  </sodipodi:namedview>')
    lines.extend(body)
    lines.append("</svg>")
    return "\n".join(lines)


# ---------------------------------------------------------------------------
# SVG Import: parse SVG XML string back to a Document
# ---------------------------------------------------------------------------

_PX_TO_PT = 72.0 / 96.0
_USER_UNIT_SCALE: float = _PX_TO_PT


def _pt(v: float) -> float:
    """Convert a user-unit value to pt (1.0 inside objectBoundingBox clipPath)."""
    return v * _USER_UNIT_SCALE


_SVG_WS = " \t\n\x0c\r"
# A point wants a digit after it: `5.` is no number to a browser. The patterns that
# find a number inside a list take the point too, and this one then refuses it.
_SVG_NUMBER_RE = re.compile(
    r"[+-]?(?:[0-9]+(?:\.[0-9]+)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?"
)


def _trim_svg_ws(s: str) -> str:
    """Trim SVG/CSS ASCII whitespace ONLY (space, tab, LF, FF, CR).
    Non-ASCII whitespace such as U+00A0 makes a number unreadable in Chrome."""
    return s.strip(_SVG_WS)


def _parse_svg_number_strict(s: str) -> float | None:
    """Parse an untrimmed SVG/CSS finite ASCII number (no underscores, no
    non-ASCII digits, no NaN/inf, no surrounding whitespace)."""
    # fullmatch: `$` also matches before a last line feed.
    if not _SVG_NUMBER_RE.fullmatch(s):
        return None
    try:
        # The single `float()` backing the unified SVG number parser (above regex validates ASCII syntax).
        n = float(s)
    except ValueError:
        return None
    return n if math.isfinite(n) else None


def _parse_svg_number(s: str | None) -> float | None:
    """Parse an SVG numeric attribute value: trims SVG ASCII whitespace and
    applies the strict finite ASCII number grammar."""
    if s is None:
        return None
    return _parse_svg_number_strict(_trim_svg_ws(s))


def _parse_svg_number_or_pct(s: str | None) -> float | None:
    """Parse an SVG number or percentage (`50%` -> 0.5). A space before `%`
    (`50 %`) is rejected because the prefix is parsed without re-trimming."""
    if s is None:
        return None
    t = _trim_svg_ws(s)
    if t.endswith("%"):
        v = _parse_svg_number_strict(t[:-1])
        return v / 100.0 if v is not None else None
    return _parse_svg_number_strict(t)


def _safe_float(s: str | None, default: float = 0.0) -> float:
    """Parse a string as a finite SVG ASCII float, returning default on failure."""
    n = _parse_svg_number(s)
    return n if n is not None else default


_NAMED_COLORS: dict[str, tuple[int, int, int]] = {
    "aliceblue": (240, 248, 255), "antiquewhite": (250, 235, 215), "aqua": (0, 255, 255),
    "aquamarine": (127, 255, 212), "azure": (240, 255, 255), "beige": (245, 245, 220),
    "bisque": (255, 228, 196), "black": (0, 0, 0), "blanchedalmond": (255, 235, 205),
    "blue": (0, 0, 255), "blueviolet": (138, 43, 226), "brown": (165, 42, 42),
    "burlywood": (222, 184, 135), "cadetblue": (95, 158, 160), "chartreuse": (127, 255, 0),
    "chocolate": (210, 105, 30), "coral": (255, 127, 80), "cornflowerblue": (100, 149, 237),
    "cornsilk": (255, 248, 220), "crimson": (220, 20, 60), "cyan": (0, 255, 255),
    "darkblue": (0, 0, 139), "darkcyan": (0, 139, 139), "darkgoldenrod": (184, 134, 11),
    "darkgray": (169, 169, 169), "darkgreen": (0, 100, 0), "darkgrey": (169, 169, 169),
    "darkkhaki": (189, 183, 107), "darkmagenta": (139, 0, 139), "darkolivegreen": (85, 107, 47),
    "darkorange": (255, 140, 0), "darkorchid": (153, 50, 204), "darkred": (139, 0, 0),
    "darksalmon": (233, 150, 122), "darkseagreen": (143, 188, 143), "darkslateblue": (72, 61, 139),
    "darkslategray": (47, 79, 79), "darkslategrey": (47, 79, 79), "darkturquoise": (0, 206, 209),
    "darkviolet": (148, 0, 211), "deeppink": (255, 20, 147), "deepskyblue": (0, 191, 255),
    "dimgray": (105, 105, 105), "dimgrey": (105, 105, 105), "dodgerblue": (30, 144, 255),
    "firebrick": (178, 34, 34), "floralwhite": (255, 250, 240), "forestgreen": (34, 139, 34),
    "fuchsia": (255, 0, 255), "gainsboro": (220, 220, 220), "ghostwhite": (248, 248, 255),
    "gold": (255, 215, 0), "goldenrod": (218, 165, 32), "gray": (128, 128, 128),
    "green": (0, 128, 0), "greenyellow": (173, 255, 47), "grey": (128, 128, 128),
    "honeydew": (240, 255, 240), "hotpink": (255, 105, 180), "indianred": (205, 92, 92),
    "indigo": (75, 0, 130), "ivory": (255, 255, 240), "khaki": (240, 230, 140),
    "lavender": (230, 230, 250), "lavenderblush": (255, 240, 245), "lawngreen": (124, 252, 0),
    "lemonchiffon": (255, 250, 205), "lightblue": (173, 216, 230), "lightcoral": (240, 128, 128),
    "lightcyan": (224, 255, 255), "lightgoldenrodyellow": (250, 250, 210),
    "lightgray": (211, 211, 211), "lightgreen": (144, 238, 144), "lightgrey": (211, 211, 211),
    "lightpink": (255, 182, 193), "lightsalmon": (255, 160, 122), "lightseagreen": (32, 178, 170),
    "lightskyblue": (135, 206, 250), "lightslategray": (119, 136, 153),
    "lightslategrey": (119, 136, 153), "lightsteelblue": (176, 196, 222),
    "lightyellow": (255, 255, 224), "lime": (0, 255, 0), "limegreen": (50, 205, 50),
    "linen": (250, 240, 230), "magenta": (255, 0, 255), "maroon": (128, 0, 0),
    "mediumaquamarine": (102, 205, 170), "mediumblue": (0, 0, 205), "mediumorchid": (186, 85, 211),
    "mediumpurple": (147, 112, 219), "mediumseagreen": (60, 179, 113),
    "mediumslateblue": (123, 104, 238), "mediumspringgreen": (0, 250, 154),
    "mediumturquoise": (72, 209, 204), "mediumvioletred": (199, 21, 133),
    "midnightblue": (25, 25, 112), "mintcream": (245, 255, 250), "mistyrose": (255, 228, 225),
    "moccasin": (255, 228, 181), "navajowhite": (255, 222, 173), "navy": (0, 0, 128),
    "oldlace": (253, 245, 230), "olive": (128, 128, 0), "olivedrab": (107, 142, 35),
    "orange": (255, 165, 0), "orangered": (255, 69, 0), "orchid": (218, 112, 214),
    "palegoldenrod": (238, 232, 170), "palegreen": (152, 251, 152),
    "paleturquoise": (175, 238, 238), "palevioletred": (219, 112, 147),
    "papayawhip": (255, 239, 213), "peachpuff": (255, 218, 185), "peru": (205, 133, 63),
    "pink": (255, 192, 203), "plum": (221, 160, 221), "powderblue": (176, 224, 230),
    "purple": (128, 0, 128), "rebeccapurple": (102, 51, 153), "red": (255, 0, 0),
    "rosybrown": (188, 143, 143), "royalblue": (65, 105, 225), "saddlebrown": (139, 69, 19),
    "salmon": (250, 128, 114), "sandybrown": (244, 164, 96), "seagreen": (46, 139, 87),
    "seashell": (255, 245, 238), "sienna": (160, 82, 45), "silver": (192, 192, 192),
    "skyblue": (135, 206, 235), "slateblue": (106, 90, 205), "slategray": (112, 128, 144),
    "slategrey": (112, 128, 144), "snow": (255, 250, 250), "springgreen": (0, 255, 127),
    "steelblue": (70, 130, 180), "tan": (210, 180, 140), "teal": (0, 128, 128),
    "thistle": (216, 191, 216), "tomato": (255, 99, 71), "turquoise": (64, 224, 208),
    "violet": (238, 130, 238), "wheat": (245, 222, 179), "white": (255, 255, 255),
    "whitesmoke": (245, 245, 245), "yellow": (255, 255, 0), "yellowgreen": (154, 205, 50),
}


_ASCII_HEX_DIGITS = frozenset("0123456789abcdefABCDEF")


def _split_comma_wsp(raw: str) -> list[str] | None:
    """Split an SVG comma-or-whitespace token list, refusing leading, trailing,
    or consecutive commas. Mirrors Rust `split_comma_wsp`."""
    s = _trim_svg_ws(raw)
    if not s:
        return []
    if s.startswith(","):
        return None
    out: list[str] = []
    n = len(s)
    i = 0
    while i < n:
        start = i
        paren = 0
        while i < n and (paren > 0 or s[i] not in (",", " ", "\t", "\n", "\f", "\r")):
            if s[i] == "(":
                paren += 1
            elif s[i] == ")":
                if paren == 0:
                    return None
                paren -= 1
            i += 1
        if paren != 0 or i == start:
            return None
        out.append(s[start:i])
        while i < n and s[i] in (" ", "\t", "\n", "\f", "\r"):
            i += 1
        if i >= n:
            break
        if s[i] == ",":
            i += 1
            while i < n and s[i] in (" ", "\t", "\n", "\f", "\r"):
                i += 1
            if i >= n or s[i] == ",":
                return None
    return out


def _parse_svg_number_list(raw: str) -> list[float] | None:
    """Parse an SVG `<list-of-numbers>` (`rotate`, etc.). Mirrors Rust `parse_svg_number_list`."""
    s = _trim_svg_ws(raw)
    if not s:
        return []
    n = len(s)
    i = 0
    if s[i] == ",":
        return None
    out: list[float] = []
    while i < n:
        start = i
        if s[i] in "+-":
            i += 1
        int_start = i
        while i < n and "0" <= s[i] <= "9":
            i += 1
        has_digits = i > int_start
        if i < n and s[i] == ".":
            i += 1
            frac_start = i
            while i < n and "0" <= s[i] <= "9":
                i += 1
            has_digits = has_digits or (i > frac_start)
        if not has_digits:
            return None
        if i < n and s[i] in "eE":
            j = i + 1
            if j < n and s[j] in "+-":
                j += 1
            exp_start = j
            while j < n and "0" <= s[j] <= "9":
                j += 1
            if j > exp_start:
                i = j
        v = _parse_svg_number_strict(s[start:i])
        if v is None:
            return None
        out.append(v)
        while i < n and s[i] in (" ", "\t", "\n", "\f", "\r"):
            i += 1
        if i >= n:
            break
        if s[i] == ",":
            i += 1
            while i < n and s[i] in (" ", "\t", "\n", "\f", "\r"):
                i += 1
            # One comma after the last number is no harm to a browser.
            if i < n and s[i] == ",":
                return None
    return out


_BLACK_CSS = ("srgb", 0.0, 0.0, 0.0, 1.0)


def _parse_color_raw(s: str, current_color=None):
    """Parse color string into an uncut CSS Color 4/5 tuple."""
    from .svg_color4 import parse_css_color4_raw
    return parse_css_color4_raw(
        s,
        named_colors=_NAMED_COLORS,
        num_strict=_parse_svg_number_strict,
        allow_transparent=True,
        current_color=current_color,
    )


def _parse_color_opt(s: str, current_color=None, allow_transparent: bool = False) -> Color | None:
    """Parse color string without logging: CSS Color 4/5 named/system/hex/functional."""
    from .svg_color4 import parse_css_color4
    rgba = parse_css_color4(
        s,
        named_colors=_NAMED_COLORS,
        num_strict=_parse_svg_number_strict,
        allow_transparent=allow_transparent,
        current_color=current_color,
    )
    if rgba is None:
        return None
    return RgbColor(rgba[0], rgba[1], rgba[2], rgba[3])


def _parse_color(s: str) -> Color | None:
    """Parse color string: rgb()/rgba(), #RRGGBB, #RGB, named colors, or 'none'."""
    s = _trim_svg_ws(s)
    if _ascii_lower(s) == "none":
        return None
    c = _parse_color_opt(s)
    if c is not None:
        return c
    import logging
    logging.warning("Unrecognized SVG color value: %s", s)
    return None


def _is_valid_color_value(s: str) -> bool:
    """Whether ``s`` is a valid CSS ``color`` value (not an unknown name)."""
    return _parse_color_raw(s, current_color=_BLACK_CSS) is not None


def _split_paint_url(v: str) -> tuple[str, str, str] | None:
    """Parse a leading CSS `url(...)` token (case-insensitive, quoted or unquoted).
    Returns `(url_head, url, fallback_rest)`, the address with its escapes read and the
    spaces round it gone, or `None` when it is not a valid `url(...)`. The end of the
    value closes what is still open, as in CSS."""
    t = _trim_svg_ws(v)
    n = len(t)
    if n < 5 or not (t[:4].isascii() and _ascii_lower(t[:4]) == "url("):
        return None
    i = 4
    while i < n and t[i] in _SVG_WS:
        i += 1
    buf: list[str] = []
    if i < n and t[i] in ("'", '"'):
        q = t[i]
        i += 1
        while i < n:
            ch = t[i]
            if ch == q:
                i += 1
                break
            if ch == "\\":
                esc = _css_decode_escape(t, i)
                if i + 1 >= n:
                    i = n
                elif esc is None:  # a line end behind a backslash is not in the string
                    i = _skip_css_escape(t, i)
                else:
                    buf.append(esc[0])
                    i = esc[1]
            elif ch in ("\n", "\r", "\x0c"):
                return None
            else:
                buf.append(ch)
                i += 1
    else:
        while i < n and t[i] != ")" and t[i] not in _SVG_WS:
            if t[i] in ("'", '"', "("):
                return None
            if t[i] == "\\":
                esc = _css_decode_escape(t, i)
                if esc is None:
                    return None
                buf.append(esc[0])
                i = esc[1]
            else:
                buf.append(t[i])
                i += 1
    while i < n and t[i] in _SVG_WS:
        i += 1
    if i < n and t[i] != ")":
        return None
    return (t[:i + 1], _trim_svg_ws("".join(buf)), _trim_svg_ws(t[i + 1:]))


def _is_valid_paint_value(s: str) -> bool:
    """Whether ``s`` is a valid SVG ``fill``/``stroke`` paint value."""
    t = _trim_svg_ws(s)
    if _ascii_lower(t) == "none":
        return True
    if len(t) >= 4 and t[:4].isascii() and _ascii_lower(t[:4]) == "url(":
        sp = _split_paint_url(t)
        if sp is None:
            return False
        rest = sp[2]
        if not rest or _ascii_lower(rest) == "none":
            return True
        return _is_valid_color_value(rest)
    return _is_valid_color_value(t)


_PAINT_UNSET = object()


def _resolve_node_paint(node: ET.Element, above: dict[str, str]) -> dict[str, str]:
    """Resolve inherited ``fill``, ``stroke``, and ``color`` on ``node``.

    An unrecognized color name counts as not said, leaving the inherited paint
    in force (as in Chrome).
    """
    here = dict(above)

    def apply_prop(prop: str, raw: str) -> None:
        v = _trim_svg_ws(raw)
        low = _ascii_lower(v)
        if low in ("inherit", "unset", "revert"):
            return
        if low == "initial":
            here.pop(prop, None)
            return
        if prop == "color":
            if low == "currentcolor":
                return
            if _is_valid_color_value(v):
                here["color"] = (
                    _resolve_color_current_color(v, here.get("color", "rgb(0,0,0)"))
                    if _color_uses_current_color(v)
                    else v
                )
        elif _is_valid_paint_value(v):
            here[prop] = v

    for prop in ("fill", "stroke", "color"):
        val = node.get(prop)
        if val is not None:
            apply_prop(prop, val)
    style = node.get("style", "")
    if style:
        for decl in _split_css_declarations(style):
            if ":" not in decl:
                continue
            k, v = decl.split(":", 1)
            prop = _ascii_lower(_trim_svg_ws(k))
            if prop not in ("fill", "stroke", "color"):
                continue
            v, _ = _strip_top_level_important(_trim_svg_ws(v))
            apply_prop(prop, v)
    return here


def _color_uses_current_color(val: str) -> bool:
    from .svg_color4 import color_uses_current_color
    return color_uses_current_color(val)


def _resolve_color_current_color(val: str, current: str) -> str:
    t = _trim_svg_ws(val)
    if t.isascii() and _ascii_lower(t) == "currentcolor":
        return current
    if not _color_uses_current_color(t):
        return val
    from .svg_color4 import format_css_color4
    cur_css = _parse_color_raw(current)
    if cur_css is None:
        cur_css = _BLACK_CSS
    res = _parse_color_raw(t, current_color=cur_css)
    if res is not None:
        formatted = format_css_color4(res)
        if formatted is not None:
            return formatted
    return val


def _paint_uses_current_color(val: str) -> bool:
    t = _trim_svg_ws(val)
    sp = _split_paint_url(t)
    if sp is not None:
        return _color_uses_current_color(sp[2])
    return _color_uses_current_color(t)


def _resolve_paint_current_color(val: str, current: str) -> str:
    t = _trim_svg_ws(val)
    sp = _split_paint_url(t)
    if sp is not None:
        if _color_uses_current_color(sp[2]):
            return f"{sp[0]} {_resolve_color_current_color(sp[2], current)}"
        return val
    if _color_uses_current_color(t):
        return _resolve_color_current_color(t, current)
    return val


def _effective_paint(here: dict[str, str], prop: str, default: str | None) -> str | None:
    val = here.get(prop, default)
    if val is not None:
        return _resolve_paint_current_color(val, here.get("color", "rgb(0,0,0)"))
    return val


def _parse_text_fill(node: ET.Element, val=_PAINT_UNSET) -> Fill | None:
    """Text elements (<text>, <tspan>, <textPath>) have no fill_gradient slot;
    ask the same standard-gradient reader as shapes so degenerate gradients
    (0-stop, 1-stop, zero-vector/zero-radius pad/repeat/reflect, singular
    gradientTransform) resolve in one place (rows 677, 740). Mirrors Rust
    `parse_text_fill`."""
    if val is _PAINT_UNSET:
        val = node.get("fill")
    if val is None or _ascii_lower(_trim_svg_ws(val)) == "none":
        return None
    gid = _paint_url_id(val)
    if gid is not None and gid in _ACTIVE_STD_GRADIENTS:
        kind, payload = _resolve_std_gradient(_ACTIVE_STD_GRADIENTS[gid], None, False)
        if kind in ("solid", "first_stop") and payload is not None:
            c, stop_alpha = payload
            opacity = _safe_float(node.get("fill-opacity"), 1.0) * stop_alpha
            return Fill(c, opacity)
        if kind == "empty":
            return None
    return _parse_fill(node, val)


def _parse_fill(node: ET.Element, val=_PAINT_UNSET) -> Fill | None:
    if val is _PAINT_UNSET:
        val = node.get("fill")
    if val is None or _ascii_lower(_trim_svg_ws(val)) == "none":
        return None
    if _split_paint_url(val) is not None:
        fb = _paint_fallback(val)
        if not fb or _ascii_lower(fb) == "none":
            return None
        val = fb
    c = _parse_color(val)
    if c is None:
        return None
    opacity = _safe_float(node.get("fill-opacity"), 1.0)
    return Fill(c, opacity)


def _dash_fit_six(vals: list[float]) -> list[float]:
    """Fit a parsed dash-array list into the 6-entry model ceiling: keep any
    exact repeating SVG period of length <= 6, otherwise truncate to 6."""
    n = len(vals)
    if n <= 6:
        return vals
    eff = vals if (n % 2 == 0) else (vals + vals)
    eff_len = len(eff)
    for p in range(1, 7):
        cand = vals[:p]
        cyc = cand if (p % 2 == 0) else (cand + cand)
        c = len(cyc)
        if eff_len % c == 0 and all(abs(eff[i] - cyc[i % c]) <= 1e-9 for i in range(eff_len)):
            return cand
    return vals[:6]


def _parse_stroke(node: ET.Element, val=_PAINT_UNSET) -> Stroke | None:
    if val is _PAINT_UNSET:
        val = node.get("stroke")
    if val is None or _ascii_lower(_trim_svg_ws(val)) == "none":
        return None
    if _split_paint_url(val) is not None:
        # Black holds the line's width for a gradient, or for a pattern, which is
        # not read; `_apply_gradient_attrs` takes it off where the link names nothing.
        fb = _paint_fallback(val)
        c = (_parse_color(fb) if fb and _ascii_lower(fb) != "none" else None) or RgbColor(0.0, 0.0, 0.0)
    else:
        c = _parse_color(val)
        if c is None:
            return None
    width = _pt(_safe_float(node.get("stroke-width"), 1.0))
    lc_str = node.get("stroke-linecap", "butt")
    lj_str = node.get("stroke-linejoin", "miter")
    lc = {"butt": LineCap.BUTT, "round": LineCap.ROUND, "square": LineCap.SQUARE}.get(lc_str, LineCap.BUTT)
    lj = {"miter": LineJoin.MITER, "round": LineJoin.ROUND, "bevel": LineJoin.BEVEL}.get(lj_str, LineJoin.MITER)
    opacity = _safe_float(node.get("stroke-opacity"), 1.0)
    # `stroke-dasharray` separates by commas, whitespace or both, and `none`
    # means no dashing. Values arrive in px and are stored in pt. The ports
    # hold at most SIX, so a longer foreign list is truncated, and a token
    # that is not a number empties the pattern rather than half-reading it.
    # Mirrors the Rust `parse_stroke`.
    dashes: list[float] = []
    raw = node.get("stroke-dasharray", "")
    if _ascii_lower(_trim_svg_ws(raw)) != "none":
        toks = _split_comma_wsp(raw)
        if toks is not None:
            for tok in toks:
                v = _parse_svg_number_strict(tok)
                if v is None:
                    dashes = []
                    break
                dashes.append(_pt(v))
            dashes = _dash_fit_six(dashes)
    dash_offset_raw = _safe_float(node.get("stroke-dashoffset"), 0.0)
    dash_offset = (
        _pt(dash_offset_raw)
        if math.isfinite(dash_offset_raw) and dash_offset_raw != 0.0
        else 0.0
    )
    miter_limit = _safe_float(node.get("stroke-miterlimit"), _DEFAULT_MITER_LIMIT)
    dash_align_raw = _trim_svg_ws(node.get("data-jas-dash-align-anchors") or "")
    dash_align_anchors = dash_align_raw in ("true", "1")
    align = {"inside": StrokeAlign.INSIDE, "outside": StrokeAlign.OUTSIDE}.get(
        _jas_get(node, "stroke-align"), StrokeAlign.CENTER)
    return Stroke(c, width, lc, lj, opacity, align=align,
                  miter_limit=miter_limit, dash_pattern=tuple(dashes),
                  dash_align_anchors=dash_align_anchors,
                  dash_offset=dash_offset,
                  start_arrow=Arrowhead.from_string(_jas_get(node, "start-arrow")),
                  end_arrow=Arrowhead.from_string(_jas_get(node, "end-arrow")),
                  start_arrow_scale=_safe_float(_jas_get(node, "start-arrow-scale"), 100.0),
                  end_arrow_scale=_safe_float(_jas_get(node, "end-arrow-scale"), 100.0),
                  arrow_align=ArrowAlign.CENTER_AT_END if _jas_get(node, "arrow-align") == "center_at_end"
                  else ArrowAlign.TIP_AT_END)


_TF_NUM_RE = re.compile(r"[+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?")
_ONE_COMMA_RE = re.compile(r"[ \t\n\f\r]*,?[ \t\n\f\r]*")


def _parse_svg_numbers_all(s: str) -> list[float] | None:
    """Parse a strict SVG number list (ASCII SVG whitespace only, at most one
    comma between numbers, no leading or trailing comma), returning None on any
    syntax error."""
    t = _trim_svg_ws(s)
    args: list[float] = []
    pos = 0
    n = len(t)
    while pos < n:
        if args:
            pos = _ONE_COMMA_RE.match(t, pos).end()
        m = _TF_NUM_RE.match(t, pos)
        if not m:
            return None
        v = _parse_svg_number_strict(m.group(0))
        if v is None:
            return None
        args.append(v)
        pos = m.end()
    return args


def _parse_transform_str(val: str, scale_lengths: bool = True) -> Transform | None:
    """Parse an SVG transform list (matrix, translate, scale, rotate, skewX, skewY)
    matching Chrome's grammar: ASCII SVG whitespace only, at most one comma
    between functions, and no leading or trailing comma."""
    def _len(v: float) -> float:
        return _pt(v) if scale_lengths else v

    acc: Transform | None = None
    rest = _trim_svg_ws(val)
    while rest:
        if acc is not None:
            rest = rest[_ONE_COMMA_RE.match(rest).end():]
        open_i = rest.find("(")
        if open_i < 0:
            return None
        close_i = rest.find(")", open_i)
        if close_i < 0:
            return None
        name = rest[:open_i].rstrip(_SVG_WS)
        inner = rest[open_i + 1:close_i]
        args = _parse_svg_numbers_all(inner)
        if args is None:
            return None
        if name == "matrix" and len(args) == 6:
            f = Transform(a=args[0], b=args[1], c=args[2],
                          d=args[3], e=_len(args[4]), f=_len(args[5]))
        elif name == "translate" and len(args) in (1, 2):
            ty = args[1] if len(args) == 2 else 0.0
            f = Transform.translate(_len(args[0]), _len(ty))
        elif name == "scale" and len(args) in (1, 2):
            sy = args[1] if len(args) == 2 else args[0]
            f = Transform.scale(args[0], sy)
        elif name == "rotate" and len(args) == 1:
            f = Transform.rotate(args[0])
        elif name == "rotate" and len(args) == 3:
            f = Transform.rotate(args[0]).around_point(_len(args[1]), _len(args[2]))
        elif name == "skewX" and len(args) == 1:
            f = Transform.shear(math.tan(math.radians(args[0])), 0.0)
        elif name == "skewY" and len(args) == 1:
            f = Transform.shear(0.0, math.tan(math.radians(args[0])))
        else:
            return None
        acc = f if acc is None else acc.multiply(f)
        rest = rest[close_i + 1:]
    return acc


def _parse_transform(node: ET.Element) -> Transform | None:
    val = node.get("transform")
    if val is None:
        return None
    return _parse_transform_str(val, scale_lengths=True)


# ---------------------------------------------------------------------------
# Standard SVG gradients (I1b-2, I1b-3, Row 606)
# ---------------------------------------------------------------------------

_STD_GRADIENT_INHERITED = (
    "x1", "y1", "x2", "y2", "cx", "cy", "r", "fx", "fy",
    "gradientUnits", "gradientTransform", "spreadMethod",
)

_ACTIVE_STD_GRADIENTS: dict[str, dict] = {}
# The ids of the file's patterns, which are not read (row 900).
_ACTIVE_PATTERNS: set[str] = set()


def _absolute_length_px(s: str) -> float | None:
    v = _flatten_svg_length_px(s, math.nan, math.nan, None, math.nan, math.nan)
    return v if v is not None and math.isfinite(v) else None


def _parse_view_box(vb_raw: str | None) -> tuple[float, float, float, float] | None:
    """The four numbers of a `viewBox`, or None when it cannot be read. Between
    two numbers stands white space with at most one comma in it, or nothing
    where the next number can only be the next number (`0-5`). Any other thing
    in it, a fifth number too, makes the whole box unreadable, and so does a
    size below zero: a browser draws as if there were no box. A browser draws
    nothing at all in a box of size zero; an editor opens what is in it."""
    s = _trim_svg_ws(vb_raw or "")
    pos = 0
    vb: list[float] = []
    for i in range(4):
        if i > 0:
            pos = _ONE_COMMA_RE.match(s, pos).end()
        m = _TF_NUM_RE.match(s, pos)
        v = _parse_svg_number_strict(m.group(0)) if m else None
        if v is None:
            return None
        vb.append(v)
        pos = m.end()
    if pos == len(s) and vb[2] > 0.0 and vb[3] > 0.0:
        return (vb[0], vb[1], vb[2], vb[3])
    return None


def _root_font_px(root: ET.Element) -> float:
    """Computed root `<svg>` font-size in CSS px (default 16px, matching Chrome)."""
    raw = root.get("font-size")
    if raw is None:
        return 16.0
    init_vw, init_vh = _root_viewport_size(root.attrib, 16.0)
    v = _settle_font_size(raw, 16.0, 16.0, init_vw, init_vh)
    return v if (v is not None and math.isfinite(v)) else 16.0


def _root_length_px(s: str, root_font: float) -> float | None:
    """Concrete root `<svg>` width/height length in CSS px (absolute, font-relative,
    or calc() thereof; rejects `%`, viewport-relative units, and negative values)."""
    v = _flatten_svg_length_px(s, math.nan, root_font, root_font, math.nan, math.nan)
    return v if (v is not None and math.isfinite(v) and v >= 0.0) else None


def _root_user_unit_pt(root: ET.Element) -> float:
    """Points per user unit from the root `<svg>`'s `width`/`height` over its
    `viewBox` (SVG 1.1 §7.7), matching Rust `root_user_unit_pt`.
    """
    vb = _parse_view_box(root.get("viewBox"))
    if vb is None:
        return _PX_TO_PT
    root_font = _root_font_px(root)
    w_raw = root.get("width")
    h_raw = root.get("height")
    w = _root_length_px(w_raw, root_font) if w_raw is not None else None
    h = _root_length_px(h_raw, root_font) if h_raw is not None else None
    sx = (w / vb[2]) if w is not None else None
    sy = (h / vb[3]) if h is not None else None
    if sx is not None and sy is not None:
        px_per_unit = min(sx, sy)
    elif sx is not None:
        px_per_unit = sx
    elif sy is not None:
        px_per_unit = sy
    else:
        px_per_unit = 1.0
    return px_per_unit * _PX_TO_PT if (math.isfinite(px_per_unit) and px_per_unit > 0.0) else _PX_TO_PT


def _link_fragment_id(raw: str) -> str | None:
    """Decode a same-document SVG/CSS link URL (`#id`) to its target element id.

    Mirrors WHATWG URL fragment parsing + Blink's `DecodeURLEscapeSequences`
    (Row 768): ASCII tabs and newlines (`\\t`, `\\n`, `\\r`) are stripped from the
    URL, leading/trailing SVG whitespace is trimmed, one leading `#` is removed,
    valid `%XX` hex escapes are percent-decoded on UTF-8 bytes (broken `%`
    sequences stay literal), and the byte buffer is decoded as strict UTF-8 with
    ISO-8859-1 fallback. Returns `None` when there is no leading `#` or the
    fragment is empty.
    """
    cleaned = raw.replace("\t", "").replace("\n", "").replace("\r", "")
    s = _trim_svg_ws(cleaned)
    if len(s) < 2 or not s.startswith("#"):
        return None
    bs = s[1:].encode("utf-8")
    n = len(bs)
    out = bytearray()
    i = 0
    while i < n:
        if bs[i] == 0x25 and i + 2 < n:  # '%'
            b1, b2 = bs[i + 1], bs[i + 2]
            h1 = (
                b1 - 48 if 48 <= b1 <= 57
                else (b1 - 55 if 65 <= b1 <= 70 else (b1 - 87 if 97 <= b1 <= 102 else -1))
            )
            h2 = (
                b2 - 48 if 48 <= b2 <= 57
                else (b2 - 55 if 65 <= b2 <= 70 else (b2 - 87 if 97 <= b2 <= 102 else -1))
            )
            if h1 >= 0 and h2 >= 0:
                out.append((h1 << 4) | h2)
                i += 3
                continue
        out.append(bs[i])
        i += 1
    try:
        return out.decode("utf-8")
    except UnicodeDecodeError:
        return out.decode("latin-1")


def _paint_url_id(v: str) -> str | None:
    sp = _split_paint_url(v)
    if sp is None:
        return None
    return _link_fragment_id(sp[1])


def _paint_fallback(v: str) -> str:
    sp = _split_paint_url(v)
    return sp[2] if sp is not None else ""


def _inline_style_map(node: ET.Element) -> dict[str, str]:
    out: dict[str, str] = {}
    style = node.get("style", "")
    if not style:
        return out
    for decl in _split_css_declarations(style):
        if ":" not in decl:
            continue
        k, v = decl.split(":", 1)
        val, _ = _strip_top_level_important(_trim_svg_ws(v))
        out[_ascii_lower(_trim_svg_ws(k))] = val
    return out


def _node_current_color_css(node: ET.Element, inherited):
    styles = _inline_style_map(node)
    raw = styles.get("color", node.get("color"))
    if raw is None:
        return inherited
    t = _trim_svg_ws(raw)
    low = _ascii_lower(t)
    if low == "initial":
        return None
    if low in ("inherit", "unset", "revert", "currentcolor"):
        return inherited
    if low == "transparent":
        return ("srgb", 0.0, 0.0, 0.0, 0.0)
    c = _parse_color_raw(t, current_color=inherited if inherited is not None else _BLACK_CSS)
    return c if c is not None else inherited


def _resolve_stop_color(raw: str | None, current: tuple[RgbColor, float] | None) -> tuple[RgbColor, float]:
    t = _trim_svg_ws(raw if raw is not None else "black")
    low = _ascii_lower(t)
    if low == "transparent":
        return (RgbColor(0.0, 0.0, 0.0), 0.0)
    if low == "currentcolor":
        return current if current is not None else (RgbColor(0.0, 0.0, 0.0), 1.0)
    c = _parse_color_opt(t)
    if c is None:
        return (RgbColor(0.0, 0.0, 0.0), 1.0)
    r, g, b, a = c.to_rgba()
    return (RgbColor(r, g, b), min(max(a, 0.0), 1.0))


def _rgb_to_hex(r: float, g: float, b: float) -> str:
    ri = int(math.floor(min(max(r, 0.0), 1.0) * 255.0 + 0.5))
    gi = int(math.floor(min(max(g, 0.0), 1.0) * 255.0 + 0.5))
    bi = int(math.floor(min(max(b, 0.0), 1.0) * 255.0 + 0.5))
    return f"#{ri:02x}{gi:02x}{bi:02x}"


def _node_stop_opacity(node: ET.Element, parent_so: float) -> float:
    styles = _inline_style_map(node)
    for raw in (styles.get("stop-opacity"), node.get("stop-opacity")):
        if raw is None:
            continue
        t = _trim_svg_ws(raw)
        low = _ascii_lower(t) if t.isascii() else ""
        if low == "inherit":
            return parent_so
        if low in ("initial", "unset", "revert"):
            return 1.0
        v = _parse_css_alpha(t)
        if v is not None:
            return min(max(v, 0.0), 1.0)
    return 1.0


def _node_stop_color(
    node: ET.Element,
    parent_sc: tuple[RgbColor, float] | str,
) -> tuple[RgbColor, float] | str:
    """The computed ``stop-color``; a ``str`` holds an expression using ``currentColor``,
    which goes down to what inherits it unresolved so the stop's own ``color`` answers it."""
    styles = _inline_style_map(node)
    for raw in (styles.get("stop-color"), node.get("stop-color")):
        if raw is None:
            continue
        t = _trim_svg_ws(raw)
        low = _ascii_lower(t) if t.isascii() else ""
        if low == "inherit":
            return parent_sc
        if low in ("initial", "unset", "revert"):
            return (RgbColor(0.0, 0.0, 0.0), 1.0)
        if low == "transparent":
            return (RgbColor(0.0, 0.0, 0.0), 0.0)
        if _color_uses_current_color(t) and _is_valid_color_value(t):
            return t
        c = _parse_color_opt(t)
        if c is not None:
            r, g, b, a = c.to_rgba()
            return (RgbColor(r, g, b), min(max(a, 0.0), 1.0))
    return (RgbColor(0.0, 0.0, 0.0), 1.0)


def _collect_std_gradients(
    root: ET.Element,
    init_color,
    out: dict[str, dict],
) -> None:
    black_stop = (RgbColor(0.0, 0.0, 0.0), 1.0)
    stack: list[tuple[ET.Element, object, float, tuple[RgbColor, float] | str]] = [
        (root, init_color, 1.0, black_stop)
    ]
    while stack:
        node, inherited_color, parent_so, parent_sc = stack.pop()
        here_color = _node_current_color_css(node, inherited_color)
        here_so = _node_stop_opacity(node, parent_so)
        here_sc = _node_stop_color(node, parent_sc)
        tag = _strip_ns(node.tag)
        if tag in ("linearGradient", "radialGradient"):
            gid = node.get("id")
            if gid:
                stops: list[GradientStop] = []
                raw_colors: list[RgbColor] = []
                prev_off = 0.0
                for c in node:
                    if _strip_ns(c.tag) != "stop":
                        continue
                    off = _parse_svg_number_or_pct(c.get("offset") or "0")
                    off = max(min(max(off if off is not None else 0.0, 0.0), 1.0), prev_off)
                    prev_off = off
                    stop_cur = _node_current_color_css(c, here_color)
                    sc = _node_stop_color(c, here_sc)
                    if isinstance(sc, str):
                        parsed = _parse_color_opt(
                            sc,
                            current_color=stop_cur if stop_cur is not None else _BLACK_CSS,
                            allow_transparent=True,
                        )
                        if parsed is not None:
                            pr, pg, pb, pa = parsed.to_rgba()
                            col, col_alpha = RgbColor(pr, pg, pb), min(max(pa, 0.0), 1.0)
                        else:
                            col, col_alpha = black_stop
                    else:
                        col, col_alpha = sc
                    so = _node_stop_opacity(c, here_so)
                    r, g, b, _ = col.to_rgba()
                    op = so * col_alpha
                    raw_colors.append(RgbColor(r, g, b))
                    stops.append(GradientStop(
                        color=_rgb_to_hex(r, g, b),
                        location=off * 100.0,
                        opacity=op * 100.0,
                        midpoint_to_next=50.0,
                    ))
                attrs: dict[str, str] = {}
                for k, v in node.attrib.items():
                    if k == f"{{{_XLINK_NS}}}href":
                        attrs["xlink:href"] = v
                    else:
                        attrs[k] = v
                out[gid] = {
                    "radial": tag == "radialGradient",
                    "user_space": attrs.get("gradientUnits") == "userSpaceOnUse",
                    "attrs": attrs,
                    "stops": stops,
                    "raw_colors": raw_colors,
                }
        children = list(node)
        for child in reversed(children):
            stack.append((child, here_color, here_so, here_sc))


def _resolve_std_gradient_hrefs(found: dict[str, dict]) -> None:
    def _href_of(d: dict) -> str | None:
        h = d["attrs"]["href"] if "href" in d["attrs"] else d["attrs"].get("xlink:href")
        if h is None:
            return None
        return _link_fragment_id(h)

    resolved: dict[str, dict] = {}
    for gid, own in found.items():
        attrs = dict(own["attrs"])
        stops = list(own["stops"])
        raw_colors = list(own.get("raw_colors", []))
        seen = {gid}
        nxt = _href_of(own)
        while nxt is not None:
            if nxt in seen:
                break
            seen.add(nxt)
            anc = found.get(nxt)
            if anc is None:
                break
            for k in _STD_GRADIENT_INHERITED:
                if k not in attrs and k in anc["attrs"]:
                    attrs[k] = anc["attrs"][k]
            if not stops:
                stops = list(anc["stops"])
                raw_colors = list(anc.get("raw_colors", []))
            nxt = _href_of(anc)
        resolved[gid] = {
            "radial": own["radial"],
            "user_space": attrs.get("gradientUnits") == "userSpaceOnUse",
            "attrs": attrs,
            "stops": stops,
            "raw_colors": raw_colors,
        }
    found.clear()
    found.update(resolved)


def _remap_linear_stops(
    stops: list[GradientStop],
    angle_deg: float,
    parent: tuple[float, float, float, float],
    fragment: tuple[float, float, float, float],
) -> list[GradientStop]:
    """Mirror Rust `gradient_remap::remap_linear_stops`."""
    if len(stops) < 2:
        return list(stops)

    def _axis_frame(bbox: tuple[float, float, float, float]) -> tuple[float, float]:
        bx, by, bw, bh = bbox
        rad = math.radians(angle_deg)
        ux = math.cos(rad)
        uy = -math.sin(rad)
        cx = bx + bw / 2.0
        cy = by + bh / 2.0
        half_diag = math.hypot(bw, bh) / 2.0
        return (cx * ux + cy * uy, half_diag)

    parent_centre, parent_half = _axis_frame(parent)
    frag_centre, frag_half = _axis_frame(fragment)
    if frag_half <= 0.0:
        return list(stops)

    remapped: list[GradientStop] = []
    for s in stops:
        absolute = parent_centre + (2.0 * s.location / 100.0 - 1.0) * parent_half
        remapped.append(GradientStop(
            color=s.color,
            location=50.0 * ((absolute - frag_centre) / frag_half + 1.0),
            opacity=s.opacity,
            midpoint_to_next=s.midpoint_to_next,
        ))
    return _cut_to_line(remapped)


def _cut_to_line(remapped: list[GradientStop]) -> list[GradientStop]:
    """``remapped`` from 0 to 100, with the colour it has at each end."""
    def _sample(at: float) -> tuple[str, float]:
        first = remapped[0]
        last = remapped[-1]
        if at <= first.location:
            return (first.color, first.opacity)
        if at >= last.location:
            return (last.color, last.opacity)
        for a, b in zip(remapped, remapped[1:]):
            if a.location <= at <= b.location:
                span = b.location - a.location
                if span <= 0.0:
                    return (b.color, b.opacity)
                t = (at - a.location) / span
                ca = _parse_color_opt(a.color) or RgbColor(0.0, 0.0, 0.0)
                cb = _parse_color_opt(b.color) or RgbColor(0.0, 0.0, 0.0)
                ar, ag, ab, _ = ca.to_rgba()
                br, bg, bb, _ = cb.to_rgba()
                col = _rgb_to_hex(
                    ar + (br - ar) * t,
                    ag + (bg - ag) * t,
                    ab + (bb - ab) * t,
                )
                return (col, a.opacity + (b.opacity - a.opacity) * t)
        return (last.color, last.opacity)

    out: list[GradientStop] = []
    c0, o0 = _sample(0.0)
    out.append(GradientStop(color=c0, location=0.0, opacity=o0, midpoint_to_next=remapped[0].midpoint_to_next))
    for s in remapped:
        if 0.0 < s.location < 100.0:
            out.append(s)
    c1, o1 = _sample(100.0)
    out.append(GradientStop(color=c1, location=100.0, opacity=o1, midpoint_to_next=remapped[-1].midpoint_to_next))
    return out


def _spread_linear(
    stops: list[GradientStop], spread: SpreadMethod, lo: float, hi: float,
) -> tuple[list[GradientStop], SpreadMethod]:
    """The stops of a linear gradient that repeats or reflects, whose one length
    goes from ``lo`` to ``hi`` on the line it has here (GRADIENT.md, *How it is
    drawn*): with a stop at each end of the length, moved along by whole lengths
    where it lies outside the line. One that no move brings inside is longer than
    half the line, and at most two of it are seen: they are said, as a pad."""
    first, last = stops[0], stops[-1]
    said = [*([dataclasses.replace(first, location=0.0)] if first.location > 0.0 else []), *stops,
            *([dataclasses.replace(last, location=100.0)] if last.location < 100.0 else [])]
    back = [dataclasses.replace(s, location=100.0 - s.location) for s in reversed(said)]
    length = hi - lo

    def say(start: float, turn: int) -> list[GradientStop]:
        one = back if spread == SpreadMethod.REFLECT and turn % 2 else said
        return [dataclasses.replace(s, location=start + length * s.location / 100.0) for s in one]

    if lo >= -1e-9 and hi <= 100.0 + 1e-9:
        return say(lo, 0), spread
    turn = math.floor(lo / length)
    start = lo - turn * length
    if start + length <= 100.0 + 1e-9:
        return say(start, turn), spread
    before, after = say(start - length, turn + 1) if start > 0.0 else [], say(start, turn)
    if before and spread == SpreadMethod.REFLECT:
        after = after[1:]  # the colour that the one before ends with
    return _cut_to_line(before + after), SpreadMethod.PAD


def _gradient_bbox(elem: Element) -> tuple[float, float, float, float]:
    if isinstance(elem, Rect):
        return (elem.x, elem.y, elem.width, elem.height)
    if isinstance(elem, Ellipse):
        return (elem.cx - elem.rx, elem.cy - elem.ry, elem.rx * 2.0, elem.ry * 2.0)
    if isinstance(elem, (Polyline, Polygon)):
        if not elem.points:
            return (0.0, 0.0, 0.0, 0.0)
        xs = [p[0] for p in elem.points]
        ys = [p[1] for p in elem.points]
        return (min(xs), min(ys), max(xs) - min(xs), max(ys) - min(ys))
    return elem.bounds()


def _rect_to_aabb(r: tuple[float, float, float, float] | None) -> tuple[float, float, float, float] | None:
    if r is None:
        return None
    return (r[0], r[1], r[0] + r[2], r[1] + r[3])


def _aabb_to_rect(b: tuple[float, float, float, float] | None) -> tuple[float, float, float, float]:
    if b is None:
        return (0.0, 0.0, 0.0, 0.0)
    return (b[0], b[1], b[2] - b[0], b[3] - b[1])


def _transform_obb_aabb(
    b: tuple[float, float, float, float] | None, tf: Transform | None
) -> tuple[float, float, float, float] | None:
    if b is None or tf is None:
        return b
    x0, y0, x1, y1 = b
    pts = (
        tf.apply_point(x0, y0),
        tf.apply_point(x1, y0),
        tf.apply_point(x0, y1),
        tf.apply_point(x1, y1),
    )
    return (
        min(p[0] for p in pts),
        min(p[1] for p in pts),
        max(p[0] for p in pts),
        max(p[1] for p in pts),
    )


def _union_aabb(
    a: tuple[float, float, float, float] | None,
    b: tuple[float, float, float, float] | None,
) -> tuple[float, float, float, float] | None:
    if a is None:
        return b
    if b is None:
        return a
    return (min(a[0], b[0]), min(a[1], b[1]), max(a[2], b[2]), max(a[3], b[3]))


def _leaf_object_bbox(elem: Element) -> tuple[float, float, float, float] | None:
    if isinstance(elem, Rect):
        return (elem.x, elem.y, elem.width, elem.height) if elem.width > 0.0 and elem.height > 0.0 else None
    if isinstance(elem, Circle):
        return (elem.cx - elem.r, elem.cy - elem.r, elem.r * 2.0, elem.r * 2.0) if elem.r > 0.0 else None
    if isinstance(elem, Ellipse):
        if elem.rx <= 0.0 or elem.ry <= 0.0:
            return None
        return (elem.cx - elem.rx, elem.cy - elem.ry, elem.rx * 2.0, elem.ry * 2.0)
    if isinstance(elem, Line):
        return (min(elem.x1, elem.x2), min(elem.y1, elem.y2), abs(elem.x2 - elem.x1), abs(elem.y2 - elem.y1))
    if isinstance(elem, (Polyline, Polygon)):
        if not elem.points:
            return None
        xs = [p[0] for p in elem.points]
        ys = [p[1] for p in elem.points]
        return (min(xs), min(ys), max(xs) - min(xs), max(ys) - min(ys))
    if isinstance(elem, Path):
        return _path_bounds(elem.d) if elem.d else None
    if isinstance(elem, TextPath):
        return _path_bounds(elem.d) if elem.d else None
    if isinstance(elem, Text):
        if not (elem.width > 0.0 and elem.height > 0.0) and not elem.content and all(not s.content for s in elem.tspans):
            return None
        return elem.bounds()
    if isinstance(elem, CompoundShape):
        from geometry.live import DEFAULT_PRECISION, bounds_of_polygon_set
        ps = elem.evaluate(DEFAULT_PRECISION)
        return bounds_of_polygon_set(ps) if any(ps) else None
    return None


def _has_unresolved_live(elem: Element) -> bool:
    """Whether `elem` or a descendant container/wrapper/compound holds a
    by-id or concept live element (`ReferenceElem`, `GeneratedElem`,
    `RecordedElem`) that `CompoundShape.evaluate()` cannot resolve without a
    document resolver."""
    stack: list[Element] = [elem]
    while stack:
        cur = stack.pop()
        if isinstance(cur, (ReferenceElem, GeneratedElem, RecordedElem)):
            return True
        if isinstance(cur, (Group, Layer)):
            stack.extend(cur.children)
        elif isinstance(cur, TransformedElem):
            stack.append(cur.child)
        elif isinstance(cur, CompoundShape):
            stack.extend(cur.operands)
    return False


def _compound_shape_obb(
    cs: CompoundShape,
    child_obbs: list[tuple[float, float, float, float] | None],
) -> tuple[float, float, float, float] | None:
    """Import-time unstroked local AABB for a `CompoundShape`. Plain operand
    trees evaluate the exact boolean result (`_leaf_object_bbox`); when any
    operand subtree holds an unresolved live copy whose box was read bottom-up
    from its `<g>` or `<use>`, combine the operands' placed boxes by operation."""
    if not _has_unresolved_live(cs):
        return _rect_to_aabb(_leaf_object_bbox(cs))
    placed = [
        _transform_obb_aabb(b, getattr(c, "transform", None)) if b is not None else None
        for c, b in zip(cs.operands, child_obbs)
    ]
    if cs.operation == CompoundOperation.SUBTRACT_FRONT:
        if not placed:
            return None
        survivors = placed if len(placed) < 2 else placed[:-1]
        own_obb: tuple[float, float, float, float] | None = None
        for b in survivors:
            own_obb = _union_aabb(own_obb, b)
        return own_obb
    if cs.operation == CompoundOperation.INTERSECTION:
        if not placed:
            return None
        acc: tuple[float, float, float, float] | None = None
        for b in placed:
            if b is None:
                return None
            if acc is None:
                acc = b
            else:
                x0 = max(acc[0], b[0])
                y0 = max(acc[1], b[1])
                x1 = min(acc[2], b[2])
                y1 = min(acc[3], b[3])
                if x0 >= x1 or y0 >= y1:
                    return None
                acc = (x0, y0, x1, y1)
        return acc
    own_obb = None
    for b in placed:
        own_obb = _union_aabb(own_obb, b)
    return own_obb


def _object_bounding_box(elem: Element) -> tuple[float, float, float, float]:
    """Unstroked SVG 2 geometric `objectBoundingBox` in `elem`'s own local
    coordinate space. A container's box is the union of its children's boxes,
    each mapped level-by-level into its parent (a box of boxes, matching
    Chrome 159 `getBBox()`; iterative for deep groups)."""
    order: list[tuple[Element, int]] = [(elem, -1)]
    i = 0
    while i < len(order):
        cur = order[i][0]
        if isinstance(cur, (Group, Layer)):
            order.extend((c, i) for c in cur.children)
        elif isinstance(cur, TransformedElem):
            order.append((cur.child, i))
        i += 1
    boxes: list[tuple[float, float, float, float] | None] = [None] * len(order)
    for k in range(len(order) - 1, -1, -1):
        cur, up = order[k]
        if not isinstance(cur, (Group, Layer, TransformedElem)):
            boxes[k] = _rect_to_aabb(_leaf_object_bbox(cur))
        box = boxes[k]
        if up < 0:
            break
        if box is None or getattr(cur, "visibility", Visibility.PREVIEW) == Visibility.INVISIBLE:
            continue
        box = _transform_obb_aabb(box, getattr(cur, "transform", None))
        parent = order[up][0]
        if isinstance(parent, TransformedElem):
            box = _transform_obb_aabb(box, parent.matrix)
        boxes[up] = _union_aabb(boxes[up], box)
    return _aabb_to_rect(boxes[0])


def _has_empty_object_bbox(elem: Element) -> bool:
    """Whether `elem`'s unstroked geometric objectBoundingBox has zero width or
    height (SVG 2 / Chrome 159: objectBoundingBox paint servers cannot apply
    to flat shapes and fall back to the paint's fallback colour, row 740)."""
    if isinstance(elem, Rect):
        return elem.width <= 0.0 or elem.height <= 0.0
    if isinstance(elem, Ellipse):
        return elem.rx <= 0.0 or elem.ry <= 0.0
    if isinstance(elem, Line):
        return abs(elem.x2 - elem.x1) <= 0.0 or abs(elem.y2 - elem.y1) <= 0.0
    if isinstance(elem, (Polyline, Polygon)):
        if not elem.points:
            return True
        xs = [p[0] for p in elem.points]
        ys = [p[1] for p in elem.points]
        return (max(xs) - min(xs)) <= 0.0 or (max(ys) - min(ys)) <= 0.0
    if isinstance(elem, Path):
        _, _, pw, ph = _path_bounds(elem.d)
        return pw <= 0.0 or ph <= 0.0
    return False


def _std_gradient_stop_solid(stop: GradientStop, raw_color: RgbColor | None = None) -> tuple[RgbColor, float] | None:
    c = raw_color if raw_color is not None else _parse_color(stop.color)
    if c is None:
        return None
    return (c, stop.opacity / 100.0)


def _std_gradient_average_solid(
    stops: list[GradientStop],
    raw_colors: list[RgbColor] | None = None,
) -> tuple[RgbColor, float] | None:
    """Unpremultiplied per-channel trapezoidal average of a gradient ramp over
    `[0, 1]` (Chrome 159 / Skia rule for `spreadMethod="repeat"|"reflect"` on a
    zero-length linear vector or zero/negative-radius radial gradient, row 740)."""
    parsed: list[tuple[float, float, float, float, float]] = []
    prev_t = 0.0
    for idx_s, s in enumerate(stops):
        c = raw_colors[idx_s] if (raw_colors is not None and idx_s < len(raw_colors)) else _parse_color(s.color)
        if c is None:
            return None
        r, g, b, _ = c.to_rgba()
        a = s.opacity / 100.0
        t = min(1.0, max(prev_t, s.location / 100.0))
        prev_t = t
        parsed.append((t, r, g, b, a))
    if not parsed:
        return None
    t0, r0, g0, b0, a0 = parsed[0]
    sr = t0 * r0
    sg = t0 * g0
    sb = t0 * b0
    sa = t0 * a0
    for idx in range(len(parsed) - 1):
        ta, ra, ga, ba, aa = parsed[idx]
        tb, rb, gb, bb, ab = parsed[idx + 1]
        dt = tb - ta
        sr += dt * 0.5 * (ra + rb)
        sg += dt * 0.5 * (ga + gb)
        sb += dt * 0.5 * (ba + bb)
        sa += dt * 0.5 * (aa + ab)
    t_last, rl, gl, bl, al = parsed[-1]
    tail = 1.0 - t_last
    sr += tail * rl
    sg += tail * gl
    sb += tail * bl
    sa += tail * al
    return (RgbColor(sr, sg, sb), sa)


def _resolve_std_gradient(
    defn: dict,
    bbox: tuple[float, float, float, float] | None,
    empty_obb: bool = False,
    obb_bbox: tuple[float, float, float, float] | None = None,
) -> tuple[str, object]:
    """Single reader for standard SVG gradients shared by shapes and text
    (Row 606, Row 677, Row 740). Returns `(kind, payload)` where `kind` is:
    - `'fallback'`: non-invertible `gradientTransform` or empty
      `objectBoundingBox` — paint server cannot apply; keep fallback colour or
      `none`.
    - `'empty'`: zero stops — paint server applies as transparent (overrides
      any fallback colour).
    - `'solid'`: 1 stop, or zero-length vector / non-positive radius (`pad` ->
      last stop; `repeat`/`reflect` -> ramp average over `[0, 1]`).
    - `'first_stop'`: non-degenerate multi-stop ramp queried with `bbox=None`
      (text elements without a `fill_gradient` slot).
    - `'gradient'`: non-degenerate multi-stop `Gradient` for `bbox`.
    Mirrors Rust `resolve_std_gradient` and Swift `resolveStdGradient`."""
    attrs = defn["attrs"]
    user_space = defn["user_space"]
    if not user_space and empty_obb:
        return ("fallback", None)
    tf_raw = attrs.get("gradientTransform")
    own = _parse_transform_str(tf_raw, scale_lengths=user_space) if tf_raw else None
    if own is None:
        own = Transform()
    if abs(own.a * own.d - own.b * own.c) <= 1e-12:
        return ("fallback", None)

    stops = defn["stops"]
    raw_colors = defn.get("raw_colors") or []
    if not stops:
        return ("empty", None)
    if len(stops) == 1:
        sol = _std_gradient_stop_solid(stops[0], raw_colors[0] if raw_colors else None)
        return ("solid", sol) if sol is not None else ("empty", None)

    spread = next((m for m in SpreadMethod if m.value == attrs.get("spreadMethod")), SpreadMethod.PAD)

    def _at(k: str, default: float = 0.0) -> float:
        # `_settle_place` made each one a number.
        v = _parse_svg_number_strict(attrs.get(k, ""))
        return default if v is None else _pt(v) if user_space else v

    def _degenerate_solid() -> tuple[str, object]:
        sol = (
            _std_gradient_stop_solid(stops[-1], raw_colors[-1] if len(raw_colors) == len(stops) else None)
            if spread == SpreadMethod.PAD
            else _std_gradient_average_solid(stops, raw_colors if len(raw_colors) == len(stops) else None)
        )
        return ("solid", sol) if sol is not None else ("empty", None)

    if not defn["radial"]:
        gx0, gy0, gx1, gy1 = _at("x1"), _at("y1"), _at("x2"), _at("y2")
        vx = gx1 - gx0
        vy = gy1 - gy0
        if vx * vx + vy * vy <= 0.0:
            return _degenerate_solid()
        if bbox is None:
            sol = _std_gradient_stop_solid(stops[0], raw_colors[0] if raw_colors else None)
            return ("first_stop", sol) if sol is not None else ("empty", None)
        bx, by, bw, bh = bbox
        ox, oy, ow, oh = obb_bbox if obb_bbox is not None else bbox
        a = own if user_space else Transform(a=ow, b=0.0, c=0.0, d=oh, e=ox, f=oy).multiply(own)
        q0 = a.apply_point(gx0, gy0)
        q1 = a.apply_point(gx1, gy1)
        det = a.a * a.d - a.b * a.c
        if abs(det) > 1e-12:
            tx = -a.a * vy + a.c * vx
            ty = -a.b * vy + a.d * vx
            tlen = math.hypot(tx, ty)
            if tlen <= 1e-12:
                return ("fallback", None)
            sign = -1.0 if det < 0.0 else 1.0
            ux = sign * ty / tlen
            uy = sign * -tx / tlen
        else:
            dx = q1[0] - q0[0]
            dy = q1[1] - q0[1]
            d = math.hypot(dx, dy)
            if d <= 0.0:
                return ("fallback", None)
            ux = dx / d
            uy = dy / d
        s0 = q0[0] * ux + q0[1] * uy
        s1 = q1[0] * ux + q1[1] * uy
        span = s1 - s0
        if not (span > 0.0 and math.isfinite(span)):
            return ("fallback", None)
        angle = math.degrees(math.atan2(-uy + 0.0, ux)) + 0.0
        side = span / math.sqrt(2.0)
        mid_x = (q0[0] + q1[0]) / 2.0
        mid_y = (q0[1] + q1[1]) / 2.0
        parent = (mid_x - side / 2.0, mid_y - side / 2.0, side, side)
        if spread == SpreadMethod.PAD or math.hypot(bw, bh) <= 0.0:
            placed, spread = _remap_linear_stops(stops, angle, parent, bbox), SpreadMethod.PAD
        else:
            half_line = math.hypot(bw, bh) / 2.0
            centre = (bx + bw / 2.0) * ux + (by + bh / 2.0) * uy
            lo, hi = (50.0 * ((at - centre) / half_line + 1.0) for at in (s0, s1))
            placed, spread = _spread_linear(stops, spread, lo, hi)
        placed = [dataclasses.replace(
            s, location=math.copysign(math.floor(abs(s.location * 1e9) + 0.5), s.location) / 1e9 + 0.0
        ) for s in placed]
        return ("gradient", Gradient(type=GradientType.LINEAR, angle=angle, stops=tuple(placed), spread_method=spread))

    # The file's circle; `m` below lays it on the page: a gradient's own
    # transform, and the shape's box where the circle is said in parts of it.
    c = (_at("cx"), _at("cy"))
    r = _at("r")
    f = (_at("fx", c[0]), _at("fy", c[1]))
    if r <= 0.0:
        return _degenerate_solid()
    if bbox is None:
        sol = _std_gradient_stop_solid(stops[0], raw_colors[0] if raw_colors else None)
        return ("first_stop", sol) if sol is not None else ("empty", None)
    bx, by, bw, bh = bbox
    ox, oy, ow, oh = obb_bbox if obb_bbox is not None else bbox
    m = own if user_space else Transform(a=ow, b=0.0, c=0.0, d=oh, e=ox, f=oy).multiply(own)

    place: dict[str, float] = {}
    half = max(bw, bh) / 2.0
    # The circle's image is an oval, and the colours depend on that oval and on
    # where the focus goes (GRADIENT.md, *Where a radial stands*).
    first, second, turn = _oval_axes(m, r)
    if half > 0.0 and first > 0.0 and math.isfinite(first):
        # No upper bound: a letter under a gradient as wide as the page has many
        # times its own size.
        place["radius"] = 100.0 * first / half
        aspect = min(max(100.0 * second / first, 0.01), 100.0)
        # Snapped, so that a circle is one whatever its matrix was made of.
        if aspect <= 100.0 - 1e-6:
            place["aspect_ratio"], place["angle"] = aspect, turn

    def part(v: float, at: float, length: float) -> float:
        if length <= 0.0:
            return 0.5
        scaled = (v - at) / length * 1e9
        return math.copysign(math.floor(abs(scaled) + 0.5), scaled) / 1e9 + 0.0

    x, y = m.apply_point(*c)
    place["center_x"], place["center_y"] = part(x, bx, bw), part(y, by, bh)
    if f != c:
        x, y = m.apply_point(*f)
        place["focus_x"], place["focus_y"] = part(x, bx, bw), part(y, by, bh)
    # One length of a radial that goes on ends at its last stop.
    if spread != SpreadMethod.PAD and stops[-1].location < 100.0:
        stops = [*stops, dataclasses.replace(stops[-1], location=100.0)]
    return ("gradient", Gradient(type=GradientType.RADIAL, stops=tuple(stops), spread_method=spread, **place))


def _oval_axes(m: Transform, r: float) -> tuple[float, float, float]:
    """The half-axes of the oval that `m` makes of a circle of radius `r`, the
    longer first, and how the longer one is turned: degrees,
    counter-clockwise, more than -90 and at most 90. Mirrors Rust's
    `oval_axes`."""
    # m times its transpose is the oval's quadratic form; its eigenvalues are
    # the squares.
    p, q, s = m.a * m.a + m.c * m.c, m.b * m.b + m.d * m.d, m.a * m.b + m.c * m.d
    first = math.sqrt((p + q) / 2.0 + math.hypot((p - q) / 2.0, s))
    det = abs(m.a * m.d - m.b * m.c)
    turn = -math.degrees(0.5 * math.atan2(2.0 * s, p - q))
    return first * r, det / first * r if first > 0.0 else 0.0, (turn + 180.0 if turn <= -90.0 else turn) + 0.0


def _reject_json_constant(c: str):
    raise ValueError(f"Non-standard JSON constant: {c}")


def _parse_jas_gradient_attr(node: ET.Element, name: str) -> Gradient | None:
    raw = _jas_get(node, name)
    if not raw:
        return None
    from geometry.test_json import parse_gradient
    try:
        return parse_gradient(json.loads(raw, parse_constant=_reject_json_constant))
    except (ValueError, TypeError, KeyError):
        return None


def _apply_gradient_attrs(
    node: ET.Element,
    here: dict[str, str],
    elem: Element,
    target_obb: tuple[float, float, float, float] | None = None,
) -> Element:
    """Attach `jas:fill-gradient` / `jas:stroke-gradient` (lossless record wins)
    or fall back to standard SVG `url(#id)` gradients (mirroring Rust
    `svg::apply_gradient_attrs`)."""
    # A text has a stroke and no slot for a ramp: it takes a gradient that comes
    # to one colour, or to nothing, as Rust and Swift do.
    is_text = isinstance(elem, (Text, TextPath))
    if not is_text and not hasattr(elem, "fill_gradient") and not hasattr(elem, "stroke_gradient"):
        return elem
    bbox: tuple[float, float, float, float] | None = None
    obb_bbox: tuple[float, float, float, float] | None = None
    empty_obb: bool | None = None

    def _std(prop: str, text_no_slot: bool = False) -> tuple[str, object, str] | None:
        nonlocal bbox, obb_bbox, empty_obb
        raw = here.get(prop)
        if not raw:
            return None
        raw = _resolve_paint_current_color(raw, here.get("color", "rgb(0,0,0)"))
        if _split_paint_url(raw) is None:
            return None
        gid = _paint_url_id(raw)
        if gid not in _ACTIVE_STD_GRADIENTS:
            # The colour after the link, or nothing. A pattern is there and is not
            # read: its line stays, in black.
            return None if gid in _ACTIVE_PATTERNS else ("fallback", None, raw)
        if text_no_slot:
            kind, payload = _resolve_std_gradient(_ACTIVE_STD_GRADIENTS[gid], None, False)
            return (kind, payload, raw)
        if bbox is None:
            bbox = _gradient_bbox(elem)
            obb_bbox = target_obb if target_obb is not None else _object_bounding_box(elem)
            empty_obb = _has_empty_object_bbox(elem)
        kind, payload = _resolve_std_gradient(_ACTIVE_STD_GRADIENTS[gid], bbox, bool(empty_obb), obb_bbox)
        return (kind, payload, raw)

    if hasattr(elem, "fill_gradient"):
        fg = _parse_jas_gradient_attr(node, "fill-gradient")
        if fg is not None:
            elem = with_fill_gradient(elem, fg)
        else:
            res = _std("fill")
            if res is not None:
                kind, payload, _ = res
                if kind == "gradient":
                    elem = with_fill_gradient(elem, payload)
                    # The fade of a fill lives on the Fill, which a gradient without
                    # a fallback colour does not have: it gets the solid under a
                    # gradient, the colour of the first stop (GRADIENT.md, Demotion).
                    opacity = _safe_float(node.get("fill-opacity"), 1.0)
                    if elem.fill is None and opacity < 1.0 and (first := _first_stop(payload)) is not None:
                        elem = dataclasses.replace(elem, fill=Fill(first, opacity))
                elif kind == "solid" and payload is not None:
                    c, stop_alpha = payload
                    opacity = _safe_float(node.get("fill-opacity"), 1.0) * stop_alpha
                    elem = dataclasses.replace(elem, fill=Fill(c, opacity))
                elif kind == "empty":
                    elem = dataclasses.replace(elem, fill=None)
    if not is_text and hasattr(elem, "stroke_gradient"):
        sg = _parse_jas_gradient_attr(node, "stroke-gradient")
        if sg is not None:
            elem = with_stroke_gradient(elem, sg)
        else:
            res = _std("stroke", text_no_slot=False)
            if res is not None:
                kind, payload, raw = res
                if kind == "gradient":
                    elem = with_stroke_gradient(elem, payload)
                elif kind in ("solid", "first_stop") and payload is not None:
                    c, stop_alpha = payload
                    st = getattr(elem, "stroke", None)
                    if st is not None:
                        elem = dataclasses.replace(elem, stroke=dataclasses.replace(st, color=c, opacity=st.opacity * stop_alpha))
                elif kind == "empty":
                    elem = dataclasses.replace(elem, stroke=None)
                elif kind == "fallback":
                    fb = _paint_fallback(raw)
                    has_fb = bool(fb) and _ascii_lower(fb) != "none" and _parse_color(fb) is not None
                    if not has_fb:
                        elem = dataclasses.replace(elem, stroke=None)
    return elem


def _says_current_compound_schema(node: ET.Element) -> bool:
    """Whether a saved compound shape says it was written under the schema in
    which its operands are drawn through their own transforms. An absent or
    unreadable ``data-jas-schema`` is an old file."""
    said = node.get("data-jas-schema") or ""
    return said.isascii() and said.isdigit() and int(said) >= COMPOUND_SCHEMA


def _parse_matrix_attr(node: ET.Element, attr: str) -> Transform | None:
    """Parse a ``matrix(a,b,c,d,e,f)`` value from the named attribute,
    returning None when the attribute is absent or malformed. Used for the
    Symbols P4 instance transform (data-jas-instance-transform); e/f are
    converted from px to pt to match the render CTM attr (SYMBOLS.md §4 /
    Fork F2)."""
    val = node.get(attr)
    if val is None:
        return None
    t = _trim_svg_ws(val)
    if not (t.startswith("matrix(") and t.endswith(")")):
        return None
    parts = _parse_svg_numbers_all(t[7:-1])
    if parts is not None and len(parts) == 6:
        return Transform(a=parts[0], b=parts[1], c=parts[2],
                         d=parts[3], e=_pt(parts[4]), f=_pt(parts[5]))
    return None


def _parse_opacity(node: ET.Element) -> float:
    return _safe_float(node.get("opacity"), 1.0)


def _points_numbers(s: str) -> list[float]:
    """The numbers of an SVG `points` attribute, for the shape and for its box.

    Matches Chrome: any unreadable token, leading comma, or doubled comma drops
    the entire list; one trailing comma does not."""
    t = _trim_svg_ws(s)
    nums: list[float] = []
    pos = 0
    n = len(t)
    while pos < n:
        m = _TF_NUM_RE.match(t, pos)
        if not m:
            return []
        v = _parse_svg_number_strict(m.group(0))
        if v is None:
            return []
        nums.append(v)
        pos = _ONE_COMMA_RE.match(t, m.end()).end()
    return nums


def _parse_points(s: str) -> tuple[tuple[float, float], ...]:
    """The complete `(x, y)` pairs of a `points` attribute, in points."""
    nums = _points_numbers(s)
    return tuple((_pt(nums[i]), _pt(nums[i + 1])) for i in range(0, len(nums) - 1, 2))


# SVG 2 section 9.3.9 path d-attribute parser
_PATH_WSP = frozenset(" \t\n\x0c\r")
_PATH_CMDS = frozenset("MmLlHhVvCcSsQqTtAaZz")
_PATH_F32_MAX = 3.4028234663852886e38


def _parse_path_d(d: str) -> tuple[PathCommand, ...]:
    """Parse an SVG path d attribute into PathCommands (SVG 2 section 9.3.9).

    Supports both absolute (uppercase) and relative (lowercase) commands,
    including H/h (horizontal lineto) and V/v (vertical lineto).
    All commands are converted to absolute coordinates.

    Matches browser error handling: a path must start with M/m, and on the
    first syntax error parsing stops immediately, keeping every complete
    segment parsed before the fault.
    """
    return _read_path_d(d)[0]


def _read_path_d(d: str) -> tuple[tuple[PathCommand, ...], bool]:
    """The segments before the first fault, and whether there is no fault: the
    text is one whole path, or no text at all."""
    n = len(d)
    i = 0

    def _skip_wsp() -> None:
        nonlocal i
        while i < n and d[i] in _PATH_WSP:
            i += 1

    def _skip_comma_wsp() -> None:
        nonlocal i
        _skip_wsp()
        if i < n and d[i] == ",":
            i += 1
            _skip_wsp()

    def _next_num() -> float | None:
        nonlocal i
        start = i
        if i < n and d[i] in "+-":
            i += 1
        int_start = i
        while i < n and "0" <= d[i] <= "9":
            i += 1
        has_int = i > int_start
        if i < n and d[i] == ".":
            i += 1
            frac_start = i
            while i < n and "0" <= d[i] <= "9":
                i += 1
            if i == frac_start:
                return None
        elif not has_int:
            return None
        # Chrome's SVG number parser only enters the exponent branch when a
        # character follows `e`/`E` (so `L79 76e` at EOF keeps `76` and stops
        # at `e`, whereas `L79 76e V7` stops before the `L`).
        if i + 1 < n and d[i] in "eE":
            i += 1
            if i < n and d[i] in "+-":
                i += 1
            exp_start = i
            while i < n and "0" <= d[i] <= "9":
                i += 1
            if i == exp_start:
                return None
        try:
            # Path `d` cursor: ASCII digits/dot/exponent already validated above, plus finite & f32 range check below.
            v = float(d[start:i])
        except ValueError:
            return None
        if not math.isfinite(v) or abs(v) > _PATH_F32_MAX:
            return None
        _skip_comma_wsp()
        return v

    def _next_nums(count: int) -> list[float] | None:
        vals: list[float] = []
        for _ in range(count):
            v = _next_num()
            if v is None:
                return None
            vals.append(v)
        return vals

    def _next_flag() -> bool | None:
        """An arc flag is a single '0' or '1' digit (``a2 2 0 012 2``)."""
        nonlocal i
        if i < n and d[i] in "01":
            flag = d[i] == "1"
            i += 1
            _skip_comma_wsp()
            return flag
        return None

    _skip_wsp()
    if i >= n or d[i] not in "Mm":
        return (), i >= n

    commands: list[PathCommand] = []
    cur_x = cur_y = 0.0  # current point (in px, before pt conversion)
    start_x = start_y = 0.0  # subpath start (for Z)
    cmd = ""
    read = 0  # where the last whole segment ends

    while i < n:
        c = d[i]
        if c in _PATH_CMDS:
            cmd = c
            i += 1
            _skip_wsp()
        elif cmd in ("", "Z", "z"):
            break

        if cmd in ("Z", "z"):
            commands.append(ClosePath())
            cur_x, cur_y = start_x, start_y
        elif cmd == "M":
            vals = _next_nums(2)
            if vals is None:
                break
            x, y = vals
            commands.append(MoveTo(_pt(x), _pt(y)))
            cur_x = start_x = x
            cur_y = start_y = y
            cmd = "L"  # the numbers after a move draw lines
        elif cmd == "m":
            vals = _next_nums(2)
            if vals is None:
                break
            x, y = cur_x + vals[0], cur_y + vals[1]
            commands.append(MoveTo(_pt(x), _pt(y)))
            cur_x = start_x = x
            cur_y = start_y = y
            cmd = "l"
        elif cmd == "L":
            vals = _next_nums(2)
            if vals is None:
                break
            x, y = vals
            commands.append(LineTo(_pt(x), _pt(y)))
            cur_x, cur_y = x, y
        elif cmd == "l":
            vals = _next_nums(2)
            if vals is None:
                break
            x, y = cur_x + vals[0], cur_y + vals[1]
            commands.append(LineTo(_pt(x), _pt(y)))
            cur_x, cur_y = x, y
        elif cmd == "H":
            x = _next_num()
            if x is None:
                break
            commands.append(LineTo(_pt(x), _pt(cur_y)))
            cur_x = x
        elif cmd == "h":
            dx = _next_num()
            if dx is None:
                break
            x = cur_x + dx
            commands.append(LineTo(_pt(x), _pt(cur_y)))
            cur_x = x
        elif cmd == "V":
            y = _next_num()
            if y is None:
                break
            commands.append(LineTo(_pt(cur_x), _pt(y)))
            cur_y = y
        elif cmd == "v":
            dy = _next_num()
            if dy is None:
                break
            y = cur_y + dy
            commands.append(LineTo(_pt(cur_x), _pt(y)))
            cur_y = y
        elif cmd == "C":
            vals = _next_nums(6)
            if vals is None:
                break
            x1, y1, x2, y2, x, y = vals
            commands.append(CurveTo(_pt(x1), _pt(y1), _pt(x2), _pt(y2),
                                    _pt(x), _pt(y)))
            cur_x, cur_y = x, y
        elif cmd == "c":
            vals = _next_nums(6)
            if vals is None:
                break
            x1, y1 = cur_x + vals[0], cur_y + vals[1]
            x2, y2 = cur_x + vals[2], cur_y + vals[3]
            x, y = cur_x + vals[4], cur_y + vals[5]
            commands.append(CurveTo(_pt(x1), _pt(y1), _pt(x2), _pt(y2),
                                    _pt(x), _pt(y)))
            cur_x, cur_y = x, y
        elif cmd == "S":
            vals = _next_nums(4)
            if vals is None:
                break
            x2, y2, x, y = vals
            commands.append(SmoothCurveTo(_pt(x2), _pt(y2), _pt(x), _pt(y)))
            cur_x, cur_y = x, y
        elif cmd == "s":
            vals = _next_nums(4)
            if vals is None:
                break
            x2, y2 = cur_x + vals[0], cur_y + vals[1]
            x, y = cur_x + vals[2], cur_y + vals[3]
            commands.append(SmoothCurveTo(_pt(x2), _pt(y2), _pt(x), _pt(y)))
            cur_x, cur_y = x, y
        elif cmd == "Q":
            vals = _next_nums(4)
            if vals is None:
                break
            x1, y1, x, y = vals
            commands.append(QuadTo(_pt(x1), _pt(y1), _pt(x), _pt(y)))
            cur_x, cur_y = x, y
        elif cmd == "q":
            vals = _next_nums(4)
            if vals is None:
                break
            x1, y1 = cur_x + vals[0], cur_y + vals[1]
            x, y = cur_x + vals[2], cur_y + vals[3]
            commands.append(QuadTo(_pt(x1), _pt(y1), _pt(x), _pt(y)))
            cur_x, cur_y = x, y
        elif cmd == "T":
            vals = _next_nums(2)
            if vals is None:
                break
            x, y = vals
            commands.append(SmoothQuadTo(_pt(x), _pt(y)))
            cur_x, cur_y = x, y
        elif cmd == "t":
            vals = _next_nums(2)
            if vals is None:
                break
            x, y = cur_x + vals[0], cur_y + vals[1]
            commands.append(SmoothQuadTo(_pt(x), _pt(y)))
            cur_x, cur_y = x, y
        elif cmd == "A":
            head = _next_nums(3)
            if head is None:
                break
            large_arc = _next_flag()
            sweep = _next_flag() if large_arc is not None else None
            tail = _next_nums(2) if sweep is not None else None
            if tail is None:
                break
            rx, ry, rotation = head
            x, y = tail
            commands.append(ArcTo(_pt(rx), _pt(ry), rotation, large_arc, sweep,
                                  _pt(x), _pt(y)))
            cur_x, cur_y = x, y
        elif cmd == "a":
            head = _next_nums(3)
            if head is None:
                break
            large_arc = _next_flag()
            sweep = _next_flag() if large_arc is not None else None
            tail = _next_nums(2) if sweep is not None else None
            if tail is None:
                break
            rx, ry, rotation = head
            x, y = cur_x + tail[0], cur_y + tail[1]
            commands.append(ArcTo(_pt(rx), _pt(ry), rotation, large_arc, sweep,
                                  _pt(x), _pt(y)))
            cur_x, cur_y = x, y
        read = i

    return plain_segments(commands), read == n


_SVG_NS = "http://www.w3.org/2000/svg"
_XHTML_NS = "http://www.w3.org/1999/xhtml"
_INKSCAPE_NS = "http://www.inkscape.org/namespaces/inkscape"
_DEFAULT_MITER_LIMIT = 4.0


def _is_old_jas_svg(
    svg: str,
    *,
    mended_svg: str | None = None,
    added_prefixes: set[str] | None = None,
) -> bool:
    """Whether `svg` was written by an older version of this app, where an
    omitted `stroke-miterlimit` meant 10 rather than SVG's 4 (row 589).

    Uses ElementTree's XML parser (`start-ns` + `start` events), never raw
    substring search, so comments and text nodes cannot trigger a false match.
    Positive signals:
      1. Declares or uses `urn:jas:1` (`xmlns:jas`, `jas:*`, `urn:jas:1:*`)
         or any `data-jas-*` attribute; OR
      2. Uses Inkscape layer markup (`xmlns:inkscape` + `<g inkscape:groupmode="layer">`)
         with NONE of Inkscape's own generator attributes (`inkscape:version`,
         `sodipodi:docname`).
    """
    import io
    has_jas = False
    has_ink_ns = False
    has_ink_layer = False
    has_ink_meta = False
    root_seen = False      # the mend declares on the root alone; a deeper declaration is the file's own
    jas_clark = f"{{{_JAS_NS}}}"
    ink_clark = f"{{{_INKSCAPE_NS}}}"
    # Inkscape's own; ours (`_SODIPODI_NS`) says 0.0.
    sod_clark = "{http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd}"
    if mended_svg is None:
        added_list: list[str] = []
        src = _svg_for_parser(svg, added_list)
        skip_pfx = set(added_list)
    else:
        src = mended_svg
        skip_pfx = added_prefixes or set()
    try:
        for event, item in ET.iterparse(io.StringIO(src), events=("start-ns", "start")):
            if event == "start-ns":
                pfx, uri = item
                if not root_seen and pfx in skip_pfx:
                    continue  # synthetic declaration added by _mend_svg_namespaces, not the file's own
                if uri == _JAS_NS:
                    has_jas = True
                elif uri == _INKSCAPE_NS:
                    has_ink_ns = True
            else:
                elem, root_seen = item, True
                tag = elem.tag
                if tag.startswith(jas_clark) or tag.startswith("jas:"):
                    has_jas = True
                for k, v in elem.attrib.items():
                    if (k.startswith(jas_clark) or k.startswith("jas:")
                            or k.startswith("urn:jas:1:") or k.startswith("data-jas-")):
                        has_jas = True
                    if k in (f"{ink_clark}version", "inkscape:version",
                             f"{sod_clark}docname", "sodipodi:docname"):
                        has_ink_meta = True
                    if (_strip_ns(tag) == "g"
                            and k in (f"{ink_clark}groupmode", "inkscape:groupmode")
                            and v == "layer"):
                        has_ink_layer = True
    except ET.ParseError:
        return False
    return has_jas or (has_ink_ns and has_ink_layer and not has_ink_meta)
_XLINK_NS = "http://www.w3.org/1999/xlink"


def _parse_svg_font_size(raw: str | None, parent_px: float = 16.0) -> float | None:
    """An SVG `font-size` (a unit, a percentage, a keyword or a bare number) in
    user units; None when it says none."""
    return _settle_font_size(raw, parent_px) if raw else None


_TSPAN_STROKE_ATTRS = (
    "stroke", "stroke-width", "stroke-opacity", "stroke-linecap",
    "stroke-linejoin", "stroke-miterlimit", "stroke-dasharray",
    "stroke-dashoffset", "data-jas-dash-align-anchors",
)


def _parse_text_stroke(node: ET.Element, val=_PAINT_UNSET) -> Stroke | None:
    """Text elements (`<text>`, `<textPath>`) have no `stroke_gradient` slot;
    resolve standard SVG gradients to first-stop solid colour (or None on empty
    / unbacked fallback) just like `_parse_text_fill`."""
    if val is _PAINT_UNSET:
        val = node.get("stroke")
    if val is None or _ascii_lower(_trim_svg_ws(val)) == "none":
        return None
    stop_alpha = 1.0
    if _split_paint_url(val) is not None:
        gid = _paint_url_id(val)
        if gid in _ACTIVE_STD_GRADIENTS:
            kind, payload = _resolve_std_gradient(_ACTIVE_STD_GRADIENTS[gid], None, False)
            if kind in ("solid", "first_stop") and payload is not None:
                c, stop_alpha = payload
            elif kind == "empty":
                return None
            else:
                fb = _paint_fallback(val)
                c = _parse_color(fb) if (fb and _ascii_lower(fb) != "none") else None
                if c is None:
                    return None
        else:
            fb = _paint_fallback(val)
            c = _parse_color(fb) if (fb and _ascii_lower(fb) != "none") else None
            if c is None:
                return None
    else:
        c = _parse_color(val)
        if c is None:
            return None
    st = _parse_stroke(node, val="rgb(0,0,0)")
    if st is None:
        return None
    return dataclasses.replace(st, color=c, opacity=st.opacity * stop_alpha)


def _parse_tspan_stroke(node: ET.Element, parent_stroke: Stroke | None = None) -> Stroke | str | None:
    """Parse per-tspan three-state stroke (TSPAN.md): settle every stroke
    property with inheritance from ``parent_stroke`` (or SVG initial values
    when ``parent_stroke`` is ``None``), then compare the whole with
    ``parent_stroke``: equal -> ``None`` (inherit), no paint -> ``"none"``
    (or ``None`` when ``parent_stroke`` is also ``None`` unless explicit
    ``stroke="none"``), else the range's own ``Stroke``."""
    has_any = any(node.get(k) is not None for k in _TSPAN_STROKE_ATTRS) or (_jas_get(node, "stroke-align") is not None)
    if not has_any:
        return None
    raw_stroke = node.get("stroke")
    stop_alpha = 1.0
    if raw_stroke is not None:
        low = _ascii_lower(_trim_svg_ws(raw_stroke))
        if low in ("none", "transparent"):
            return "none"
        if _split_paint_url(raw_stroke) is not None:
            gid = _paint_url_id(raw_stroke)
            if gid in _ACTIVE_STD_GRADIENTS:
                kind, payload = _resolve_std_gradient(_ACTIVE_STD_GRADIENTS[gid], None, False)
                if kind in ("solid", "first_stop") and payload is not None:
                    c, stop_alpha = payload
                elif kind == "empty":
                    return "none" if parent_stroke is not None else None
                else:
                    fb = _paint_fallback(raw_stroke)
                    c = _parse_color(fb) if (fb and _ascii_lower(fb) != "none") else None
                    if c is None:
                        return "none" if parent_stroke is not None else None
            else:
                fb = _paint_fallback(raw_stroke)
                c = _parse_color(fb) if (fb and _ascii_lower(fb) != "none") else None
                if c is None:
                    if _is_valid_paint_value(raw_stroke):
                        return "none" if parent_stroke is not None else None
                    if parent_stroke is None:
                        return None
                    c = parent_stroke.color
        else:
            c = _parse_color(raw_stroke)
            if c is None:
                if parent_stroke is None:
                    return None
                c = parent_stroke.color
    else:
        if parent_stroke is None:
            return None
        c = parent_stroke.color

    raw_w = node.get("stroke-width")
    if raw_w is not None:
        width = _pt(_safe_float(raw_w, 1.0))
    else:
        width = parent_stroke.width if parent_stroke is not None else _pt(1.0)

    raw_lc = node.get("stroke-linecap")
    if raw_lc is not None:
        lc = {"butt": LineCap.BUTT, "round": LineCap.ROUND, "square": LineCap.SQUARE}.get(raw_lc, LineCap.BUTT)
    else:
        lc = parent_stroke.linecap if parent_stroke is not None else LineCap.BUTT

    raw_lj = node.get("stroke-linejoin")
    if raw_lj is not None:
        lj = {"miter": LineJoin.MITER, "round": LineJoin.ROUND, "bevel": LineJoin.BEVEL}.get(raw_lj, LineJoin.MITER)
    else:
        lj = parent_stroke.linejoin if parent_stroke is not None else LineJoin.MITER

    raw_op = node.get("stroke-opacity")
    if raw_op is not None:
        base_op = _safe_float(raw_op, 1.0)
    else:
        base_op = parent_stroke.opacity if parent_stroke is not None else 1.0
    opacity = base_op * stop_alpha

    raw_da = node.get("stroke-dasharray")
    if raw_da is not None:
        dashes: list[float] = []
        if _ascii_lower(_trim_svg_ws(raw_da)) != "none":
            toks = _split_comma_wsp(raw_da)
            if toks is not None:
                for tok in toks:
                    v = _parse_svg_number_strict(tok)
                    if v is None:
                        dashes = []
                        break
                    dashes.append(_pt(v))
                dashes = _dash_fit_six(dashes)
        dash_pattern = tuple(dashes)
    else:
        dash_pattern = parent_stroke.dash_pattern if parent_stroke is not None else ()

    raw_do = node.get("stroke-dashoffset")
    if raw_do is not None:
        do_v = _safe_float(raw_do, 0.0)
        dash_offset = _pt(do_v) if (math.isfinite(do_v) and do_v != 0.0) else 0.0
    else:
        dash_offset = parent_stroke.dash_offset if parent_stroke is not None else 0.0

    raw_ml = node.get("stroke-miterlimit")
    if raw_ml is not None:
        miter_limit = _safe_float(raw_ml, _DEFAULT_MITER_LIMIT)
    else:
        miter_limit = parent_stroke.miter_limit if parent_stroke is not None else _DEFAULT_MITER_LIMIT

    raw_daa = node.get("data-jas-dash-align-anchors")
    if raw_daa is not None:
        dash_align_anchors = _trim_svg_ws(raw_daa) in ("true", "1")
    else:
        dash_align_anchors = parent_stroke.dash_align_anchors if parent_stroke is not None else False

    raw_al = _jas_get(node, "stroke-align")
    if raw_al is not None:
        align = {"inside": StrokeAlign.INSIDE, "outside": StrokeAlign.OUTSIDE}.get(raw_al, StrokeAlign.CENTER)
    else:
        align = parent_stroke.align if parent_stroke is not None else StrokeAlign.CENTER

    resolved = Stroke(
        color=c,
        width=width,
        linecap=lc,
        linejoin=lj,
        opacity=opacity,
        miter_limit=miter_limit,
        align=align,
        dash_pattern=dash_pattern,
        dash_align_anchors=dash_align_anchors,
        dash_offset=dash_offset,
    )
    if parent_stroke is not None and _normalize_stroke(resolved) == _normalize_stroke(parent_stroke):
        return None
    return resolved


def _parse_tspan(node, parent_px: float = 16.0, parent_stroke: Stroke | None = None) -> list:
    """Parse an SVG ``<tspan>`` child node into one or more Tspans.

    Returns a list so SVG's multi-value ``rotate="a1 a2 a3 …"`` can
    be expanded into one tspan per glyph (each carrying its own
    rotate angle). The single-value case returns a one-element
    list. Ids are left at 0; the caller assigns fresh sequential
    ids across the whole tspan list.
    """
    from geometry.tspan import Tspan
    content = node.text or ""
    raw_fill = node.get("fill")
    if raw_fill is None:
        tspan_fill = None
    elif _ascii_lower(_trim_svg_ws(raw_fill)) in ("none", "transparent"):
        tspan_fill = "none"
    else:
        tspan_fill = _parse_text_fill(node)
        if tspan_fill is None and _split_paint_url(raw_fill) is not None and _is_valid_paint_value(raw_fill):
            tspan_fill = "none"
    tspan_stroke = _parse_tspan_stroke(node, parent_stroke)
    font_family = node.get("font-family")
    if font_family is not None:
        font_family = _family_from_css(font_family)
    fs_px = _parse_svg_font_size(node.get("font-size"), parent_px)
    font_size = _pt(fs_px) if fs_px is not None else None
    font_weight = node.get("font-weight")
    font_style = node.get("font-style")
    raw_decor = node.get("text-decoration")
    if raw_decor is not None:
        parts = [t for t in _split_svg_ws(raw_decor) if t and t != "none"]
        parts.sort()
        decoration: tuple[str, ...] | None = tuple(parts)
    else:
        decoration = None
    rotate_raw = node.get("rotate")
    rotate_vals: list[float] = (
        (_parse_svg_number_list(rotate_raw) or []) if rotate_raw is not None else []
    )
    jas_role = _jas_get(node, "role")
    def _opt_float(s):
        return _parse_svg_number(s)
    def _opt_bool(s):
        return None if s is None else (s == "true")
    def _parse_tspan_baseline_shift(raw):
        if raw is None:
            return None
        s = _trim_svg_ws(raw)
        if s.endswith("pt"):
            return _opt_float(s[:-2])
        if s.endswith("px"):
            v = _opt_float(s[:-2])
            return _pt(v) if v is not None else None
        v = _parse_svg_number_strict(s)
        return _pt(v) if v is not None else None
    def _parse_em(raw):
        if raw is None:
            return None
        s = _trim_svg_ws(raw)
        if not s.endswith("em"):
            return None
        return _opt_float(s[:-2])
    baseline_shift = _parse_tspan_baseline_shift(node.get("baseline-shift"))
    dx = _parse_em(node.get("dx"))
    letter_spacing = _parse_em(node.get("letter-spacing"))
    line_height = _opt_float(node.get("line-height"))
    font_variant = node.get("font-variant")
    text_transform = node.get("text-transform")
    text_rendering = node.get("text-rendering")
    xml_lang = node.get("{http://www.w3.org/XML/1998/namespace}lang")
    if xml_lang is None:
        xml_lang = node.get("xml:lang")
    style_name = _jas_get(node, "style-name")
    jas_aa_mode = _jas_get(node, "aa-mode")
    jas_kerning_mode = _jas_get(node, "kerning-mode")
    jas_fractional_widths = _opt_bool(_jas_get(node, "fractional-widths"))
    jas_no_break = _opt_bool(_jas_get(node, "no-break"))
    transform = _parse_transform(node)
    jas_left_indent = _opt_float(_jas_get(node, "left-indent"))
    jas_right_indent = _opt_float(_jas_get(node, "right-indent"))
    jas_hyphenate = _opt_bool(_jas_get(node, "hyphenate"))
    jas_hanging_punctuation = _opt_bool(_jas_get(node, "hanging-punctuation"))
    jas_list_style = _jas_get(node, "list-style")
    text_align = node.get("text-align")
    text_align_last = node.get("text-align-last")
    text_indent = _opt_float(node.get("text-indent"))
    jas_space_before = _opt_float(_jas_get(node, "space-before"))
    jas_space_after = _opt_float(_jas_get(node, "space-after"))
    jas_word_spacing_min = _opt_float(_jas_get(node, "word-spacing-min"))
    jas_word_spacing_desired = _opt_float(_jas_get(node, "word-spacing-desired"))
    jas_word_spacing_max = _opt_float(_jas_get(node, "word-spacing-max"))
    jas_letter_spacing_min = _opt_float(_jas_get(node, "letter-spacing-min"))
    jas_letter_spacing_desired = _opt_float(_jas_get(node, "letter-spacing-desired"))
    jas_letter_spacing_max = _opt_float(_jas_get(node, "letter-spacing-max"))
    jas_glyph_scaling_min = _opt_float(_jas_get(node, "glyph-scaling-min"))
    jas_glyph_scaling_desired = _opt_float(_jas_get(node, "glyph-scaling-desired"))
    jas_glyph_scaling_max = _opt_float(_jas_get(node, "glyph-scaling-max"))
    jas_auto_leading = _opt_float(_jas_get(node, "auto-leading"))
    jas_single_word_justify = _jas_get(node, "single-word-justify")
    jas_hyphenate_min_word = _opt_float(_jas_get(node, "hyphenate-min-word"))
    jas_hyphenate_min_before = _opt_float(_jas_get(node, "hyphenate-min-before"))
    jas_hyphenate_min_after = _opt_float(_jas_get(node, "hyphenate-min-after"))
    jas_hyphenate_limit = _opt_float(_jas_get(node, "hyphenate-limit"))
    jas_hyphenate_zone = _opt_float(_jas_get(node, "hyphenate-zone"))
    jas_hyphenate_bias = _opt_float(_jas_get(node, "hyphenate-bias"))
    jas_hyphenate_capitalized = _opt_bool(_jas_get(node, "hyphenate-capitalized"))
    base_kwargs = dict(
        fill=tspan_fill,
        stroke=tspan_stroke,
        font_family=font_family, font_size=font_size,
        font_style=font_style, font_weight=font_weight,
        text_decoration=decoration, baseline_shift=baseline_shift,
        dx=dx, letter_spacing=letter_spacing, line_height=line_height,
        font_variant=font_variant, text_transform=text_transform,
        text_rendering=text_rendering, xml_lang=xml_lang,
        style_name=style_name, jas_aa_mode=jas_aa_mode,
        jas_kerning_mode=jas_kerning_mode,
        jas_fractional_widths=jas_fractional_widths,
        jas_no_break=jas_no_break,
        transform=transform, jas_role=jas_role,
        jas_left_indent=jas_left_indent,
        jas_right_indent=jas_right_indent,
        jas_hyphenate=jas_hyphenate,
        jas_hanging_punctuation=jas_hanging_punctuation,
        jas_list_style=jas_list_style,
        text_align=text_align,
        text_align_last=text_align_last,
        text_indent=text_indent,
        jas_space_before=jas_space_before,
        jas_space_after=jas_space_after,
        jas_word_spacing_min=jas_word_spacing_min,
        jas_word_spacing_desired=jas_word_spacing_desired,
        jas_word_spacing_max=jas_word_spacing_max,
        jas_letter_spacing_min=jas_letter_spacing_min,
        jas_letter_spacing_desired=jas_letter_spacing_desired,
        jas_letter_spacing_max=jas_letter_spacing_max,
        jas_glyph_scaling_min=jas_glyph_scaling_min,
        jas_glyph_scaling_desired=jas_glyph_scaling_desired,
        jas_glyph_scaling_max=jas_glyph_scaling_max,
        jas_auto_leading=jas_auto_leading,
        jas_single_word_justify=jas_single_word_justify,
        jas_hyphenate_min_word=jas_hyphenate_min_word,
        jas_hyphenate_min_before=jas_hyphenate_min_before,
        jas_hyphenate_min_after=jas_hyphenate_min_after,
        jas_hyphenate_limit=jas_hyphenate_limit,
        jas_hyphenate_zone=jas_hyphenate_zone,
        jas_hyphenate_bias=jas_hyphenate_bias,
        jas_hyphenate_capitalized=jas_hyphenate_capitalized,
    )
    if not rotate_vals:
        return [Tspan(id=0, content=content, **base_kwargs)]
    if len(rotate_vals) == 1 or len(content) <= 1:
        return [Tspan(id=0, content=content, rotate=rotate_vals[0],
                       **base_kwargs)]
    # Multi-value rotate: split the tspan into one per glyph. Each
    # inherits the other override fields and gets the matching
    # rotate angle; the last angle is reused for any trailing glyphs
    # past the end of the list (per SVG spec).
    last_angle = rotate_vals[-1]
    out = []
    for i, ch in enumerate(content):
        angle = rotate_vals[i] if i < len(rotate_vals) else last_angle
        out.append(Tspan(id=0, content=ch, rotate=angle, **base_kwargs))
    return out


def _take_places_away(node: ET.Element) -> None:
    """Take the places out of a ``<text jas:lines="placed">``: a tspan that
    says only ``x`` and ``y``, or only ``display``, is where a line is or a line
    end nobody draws (TSPAN.md "SVG serialization"), and its words are those of
    the text or the tspan it is in. Iterative mirror of Rust ``svg/lines.rs``
    ``take_away``."""
    def _is_place(n: ET.Element) -> bool:
        return _strip_ns(n.tag) == "tspan" and bool(n.attrib) and set(n.attrib) <= {"x", "y", "display"}

    def _stream(el: ET.Element) -> list[tuple[str, object]]:
        items: list[tuple[str, object]] = []
        if el.text:
            items.append(("text", el.text))
        for ch in list(el):
            items.append(("elem", ch))
            if ch.tail:
                items.append(("text", ch.tail))
        return items

    def _put(kept: list[tuple[str, object]], text: str) -> None:
        if kept and kept[-1][0] == "text":
            kept[-1] = ("text", kept[-1][1] + text)  # type: ignore[operator]
        else:
            kept.append(("text", text))

    def _write_back(el: ET.Element, kept: list[tuple[str, object]]) -> None:
        el.text = None
        el[:] = []
        for kind, val in kept:
            if kind == "text":
                if len(el) == 0:
                    el.text = (el.text or "") + val  # type: ignore[operator]
                else:
                    el[-1].tail = (el[-1].tail or "") + val  # type: ignore[operator]
            else:
                child = val  # type: ignore[assignment]
                child.tail = None
                el.append(child)

    # Frame: [elem_or_None, placed, items, idx, kept, unwrap]
    stack: list[list] = [[None, _is_place(node), _stream(node), 0, [], False]]
    while stack:
        top = stack[-1]
        items = top[2]
        if top[3] < len(items):
            kind, val = items[top[3]]
            top[3] += 1
            if kind == "text":
                text = val  # type: ignore[assignment]
                if top[1] or not ("\n" in text and _trim_svg_ws(text) == ""):
                    _put(top[4], text)
            else:
                c = val  # type: ignore[assignment]
                if _is_place(c):
                    stack.append([c, True, _stream(c), 0, [], True])
                elif _strip_ns(c.tag) in ("tspan", "a"):
                    c.attrib.pop("x", None)
                    c.attrib.pop("y", None)
                    stack.append([c, False, _stream(c), 0, [], False])
                else:
                    top[4].append(("elem", c))
        else:
            done = stack.pop()
            if stack:
                parent_kept = stack[-1][4]
                if done[5]:  # unwrap
                    for ikind, ival in done[4]:
                        if ikind == "text":
                            _put(parent_kept, ival)  # type: ignore[arg-type]
                        else:
                            parent_kept.append((ikind, ival))
                elif done[0] is not None:
                    _write_back(done[0], done[4])
                    parent_kept.append(("elem", done[0]))
            else:
                _write_back(node, done[4])


def _collect_tspan_children(node, parent_px: float = 16.0, parent_stroke: Stroke | None = None):
    """Collect ``<tspan>`` children from an ElementTree node, in
    document order. Returns an empty tuple when none are present —
    the caller falls back to flat-content parsing.

    When a child's ``rotate`` attribute is multi-valued and the
    child has multiple characters, the tspan is split on parse into
    one per glyph — see :func:`_parse_tspan`. Ids are renumbered
    sequentially across the full flattened list.
    """
    from dataclasses import replace
    from geometry.tspan import Tspan
    if not any(_strip_ns(child.tag) == "tspan" for child in node):
        return ()
    def _is_indent(s: str | None) -> bool:
        return not s or ("\n" in s and not _trim_svg_ws(s))
    flat = []
    if not _is_indent(node.text):
        flat.append(Tspan(id=0, content=node.text))
    for child in node:
        if _strip_ns(child.tag) == "tspan":
            flat.extend(_parse_tspan(child, parent_px=parent_px, parent_stroke=parent_stroke))
        if not _is_indent(child.tail):
            flat.append(Tspan(id=0, content=child.tail))
    return tuple(replace(t, id=i) for i, t in enumerate(flat))


def _strip_ns(tag: str) -> str:
    """Strip namespace from an XML tag."""
    if tag.startswith("{"):
        return tag.split("}", 1)[1]
    return tag


def _text_anchor_from_attr(v: str | None) -> str:
    """The model's spelling of an SVG ``text-anchor``: ``middle`` and ``end``
    are kept, and ``start``, an absent attribute or anything unknown is the
    empty default, so a file that says ``start`` reads exactly like one that
    says nothing. Mirrors Rust ``text_anchor_from_attr``.
    """
    if not v:
        return ""
    stripped = _trim_svg_ws(v)
    if stripped in ("middle", "end"):
        return stripped
    return ""


_ACTIVE_CLIP_PATHS: dict[str, ET.Element] = {}
_ACTIVE_SAVED_MASKS: dict[str, ET.Element] = {}
_ACTIVE_BY_ID: dict[str, ET.Element] = {}
_TARGET_AABBS: dict[str, tuple[float, float, float, float] | None] = {}
_VISITING_CLIPS: set[str] = set()
_VISITING_MASKS: set[str] = set()


def _is_jas_saved_mask(node: ET.Element) -> bool:
    """True when ``node`` is a ``<mask>`` written by jas's SVG writer (row 607 PR A)."""
    if _strip_ns(node.tag) != "mask":
        return False
    nid = node.get("id") or ""
    if nid.startswith("jas-m"):
        return True
    jas_prefix = f"{{{_JAS_NS}}}"
    return any(k.startswith(jas_prefix) or k.startswith("jas:") for k in node.attrib)


def _collect_mask_defs(root: ET.Element) -> tuple[dict[str, ET.Element], dict[str, ET.Element]]:
    clip_paths: dict[str, ET.Element] = {}
    masks: dict[str, ET.Element] = {}
    for node in root.iter():
        nid = node.get("id")
        if not nid:
            continue
        tag = _strip_ns(node.tag)
        if tag == "clipPath":
            clip_paths.setdefault(nid, node)
        elif tag == "mask":
            masks.setdefault(nid, node)
    return clip_paths, masks


def _is_clip_child_hidden(node: ET.Element) -> bool:
    styles = _inline_style_map(node)
    disp = _ascii_lower(_trim_svg_ws(styles.get("display") or node.get("display") or ""))
    if disp == "none":
        return True
    vis = _ascii_lower(_trim_svg_ws(styles.get("visibility") or node.get("visibility") or ""))
    return vis in ("hidden", "collapse")


def _normalize_clip_element(elem: Element, clip_rule: FillRule) -> Element:
    white = Fill(color=RgbColor(1.0, 1.0, 1.0, 1.0), opacity=1.0)
    if isinstance(elem, (Polygon, Polyline)):
        if clip_rule == FillRule.EVENODD and len(elem.points) >= 2:
            cmds: list[PathCommand] = [MoveTo(elem.points[0][0], elem.points[0][1])]
            for px_pt, py_pt in elem.points[1:]:
                cmds.append(LineTo(px_pt, py_pt))
            cmds.append(ClosePath())
            return Path(d=tuple(cmds), fill=white, stroke=None, opacity=1.0,
                        transform=elem.transform, fill_rule=FillRule.EVENODD)
        return dataclasses.replace(
            elem, fill=white, stroke=None, fill_gradient=None, stroke_gradient=None,
            opacity=1.0, visibility=Visibility.PREVIEW, blend_mode=BlendMode.NORMAL, id=None)
    if isinstance(elem, Path):
        return dataclasses.replace(
            elem, fill=white, stroke=None, fill_gradient=None, stroke_gradient=None,
            opacity=1.0, visibility=Visibility.PREVIEW, blend_mode=BlendMode.NORMAL,
            fill_rule=clip_rule, id=None)
    if isinstance(elem, (Rect, Ellipse)):
        return dataclasses.replace(
            elem, fill=white, stroke=None, fill_gradient=None, stroke_gradient=None,
            opacity=1.0, visibility=Visibility.PREVIEW, blend_mode=BlendMode.NORMAL, id=None)
    if isinstance(elem, (Text, TextPath)):
        return dataclasses.replace(
            elem, fill=white, stroke=None,
            tspans=tuple(dataclasses.replace(t, fill=None, stroke=None) for t in elem.tspans),
            opacity=1.0, visibility=Visibility.PREVIEW, blend_mode=BlendMode.NORMAL, id=None)
    if isinstance(elem, Line):
        return dataclasses.replace(
            elem, stroke=None, stroke_gradient=None,
            opacity=1.0, visibility=Visibility.PREVIEW, blend_mode=BlendMode.NORMAL, id=None)
    if isinstance(elem, (Group, Layer)):
        return dataclasses.replace(
            elem,
            children=tuple(_normalize_clip_element(c, clip_rule) for c in elem.children),
            opacity=1.0, visibility=Visibility.PREVIEW, blend_mode=BlendMode.NORMAL, id=None)
    if isinstance(elem, TransformedElem):
        return dataclasses.replace(
            elem,
            child=_normalize_clip_element(elem.child, clip_rule),
            opacity=1.0, visibility=Visibility.PREVIEW, blend_mode=BlendMode.NORMAL, id=None)
    # Live variants
    kw: dict = {"opacity": 1.0, "visibility": Visibility.PREVIEW, "blend_mode": BlendMode.NORMAL, "id": None}
    if hasattr(elem, "fill"):
        kw["fill"] = white
    if hasattr(elem, "stroke"):
        kw["stroke"] = None
    return dataclasses.replace(elem, **kw)


def _mask_outside(subtree: Element, mask: Mask) -> Element:
    """``mask`` laid over ``subtree`` in the space AROUND it. A mask that an
    element holds is read inside that element's own transform, and an element
    holds one mask: either one wraps it in a plain group first."""
    if (getattr(subtree, "mask", None) is None
            and getattr(subtree, "transform", None) is None
            and not isinstance(subtree, TransformedElem)):
        return with_mask(subtree, mask)
    return Group(children=(subtree,), mask=mask)


def _resolve_clip_path(
    clip_id: str,
    target: Element,
    target_obb: tuple[float, float, float, float] | None = None,
) -> Mask | None:
    cp_node = _ACTIVE_CLIP_PATHS.get(clip_id)
    if cp_node is None or clip_id in _VISITING_CLIPS:
        return None
    _VISITING_CLIPS.add(clip_id)
    global _USER_UNIT_SCALE
    prev_scale = _USER_UNIT_SCALE
    try:
        is_obb = cp_node.get("clipPathUnits") == "objectBoundingBox"
        cp_styles = _inline_style_map(cp_node)
        outer_rule_str = _ascii_lower(_trim_svg_ws(cp_styles.get("clip-rule") or cp_node.get("clip-rule") or ""))
        outer_rule = FillRule.EVENODD if outer_rule_str == "evenodd" else FillRule.NONZERO
        # Parse `<clipPath transform="...">` in outer user units (Chrome-verified).
        cp_transform = _parse_transform(cp_node)

        if is_obb:
            _USER_UNIT_SCALE = 1.0
        children: list[Element] = []
        for child in cp_node:
            if _CLIP_SKIP_ATTR in child.attrib or _is_clip_child_hidden(child):
                continue
            rule_node = child[0] if _strip_ns(child.tag) == "g" and len(child) == 1 else child
            c_styles = _inline_style_map(rule_node)
            c_rule_str = _ascii_lower(_trim_svg_ws(c_styles.get("clip-rule") or rule_node.get("clip-rule") or ""))
            if c_rule_str == "evenodd":
                rule = FillRule.EVENODD
            elif c_rule_str == "nonzero":
                rule = FillRule.NONZERO
            else:
                rule = outer_rule
            parsed = _parse_element(child, {})
            if parsed is not None:
                children.append(_normalize_clip_element(parsed, rule))
        _USER_UNIT_SCALE = prev_scale

        if is_obb:
            bx, by, bw, bh = target_obb if target_obb is not None else _object_bounding_box(target)
            if not (bw > 0.0 and bh > 0.0):
                return Mask(subtree=Group(children=()), clip=True, invert=False,
                            disabled=False, linked=True, unlink_transform=None)
            b_mat = Transform(a=bw, b=0.0, c=0.0, d=bh, e=bx, f=by)
            combined_tf = cp_transform.multiply(b_mat) if cp_transform is not None else b_mat
        else:
            combined_tf = cp_transform

        if not children:
            subtree: Element = Group(children=(), transform=combined_tf)
        elif len(children) == 1 and combined_tf is None:
            subtree = children[0]
        else:
            subtree = Group(children=tuple(children), transform=combined_tf)

        parent_clip_val = cp_styles.get("clip-path") or cp_node.get("clip-path")
        if parent_clip_val:
            parent_cid = _clip_path_url_id(parent_clip_val)
            if parent_cid:
                parent_mask = _resolve_clip_path(parent_cid, target, target_obb)
                if parent_mask is not None:
                    subtree = _mask_outside(subtree, parent_mask)

        return Mask(subtree=subtree, clip=True, invert=False, disabled=False,
                    linked=True, unlink_transform=None)
    finally:
        _USER_UNIT_SCALE = prev_scale
        _VISITING_CLIPS.discard(clip_id)


def _recolor_alpha_mask_element(elem: Element) -> Element:
    def wf(f: Fill | None) -> Fill | None:
        if f is None:
            return None
        _, _, _, a = f.color.to_rgba()
        return Fill(color=RgbColor(1.0, 1.0, 1.0, a), opacity=f.opacity)

    def ws(s: Stroke | None) -> Stroke | None:
        if s is None:
            return None
        _, _, _, a = s.color.to_rgba()
        return dataclasses.replace(s, color=RgbColor(1.0, 1.0, 1.0, a))

    def wg(g: Gradient | None) -> Gradient | None:
        if g is None:
            return None
        return dataclasses.replace(
            g,
            stops=tuple(dataclasses.replace(st, color="#ffffff") for st in g.stops),
            nodes=tuple(dataclasses.replace(nd, color="#ffffff") for nd in g.nodes),
        )

    if isinstance(elem, (Group, Layer)):
        return dataclasses.replace(
            elem, blend_mode=BlendMode.NORMAL,
            children=tuple(_recolor_alpha_mask_element(c) for c in elem.children))
    if isinstance(elem, (Rect, Circle, Ellipse, Path, Polygon, Polyline)):
        return dataclasses.replace(
            elem, fill=wf(elem.fill), stroke=ws(elem.stroke),
            fill_gradient=wg(elem.fill_gradient), stroke_gradient=wg(elem.stroke_gradient),
            blend_mode=BlendMode.NORMAL)
    if isinstance(elem, Line):
        return dataclasses.replace(
            elem, stroke=ws(elem.stroke), stroke_gradient=wg(elem.stroke_gradient),
            blend_mode=BlendMode.NORMAL)
    if isinstance(elem, (Text, TextPath)):
        def _wts_fill(tf):
            if tf is None or tf == "none":
                return tf
            return wf(tf)
        def _wts_stroke(ts):
            if ts is None or ts == "none":
                return ts
            return ws(ts)
        return dataclasses.replace(
            elem, fill=wf(elem.fill), stroke=ws(elem.stroke),
            blend_mode=BlendMode.NORMAL,
            tspans=tuple(dataclasses.replace(t, fill=_wts_fill(t.fill), stroke=_wts_stroke(t.stroke)) for t in elem.tspans))
    return elem


def _resolve_mask_crop_rect(
    m_node: ET.Element,
    target: Element,
    target_obb: tuple[float, float, float, float] | None = None,
) -> tuple[float, float, float, float] | None:
    usu = m_node.get("maskUnits") == "userSpaceOnUse"
    # `_settle_place` made each one a number.
    x, y, w, h = (_parse_svg_number_strict(m_node.get(k) or "") or 0.0 for k in ("x", "y", "width", "height"))
    if usu:
        rx, ry, rw, rh = _pt(x), _pt(y), _pt(w), _pt(h)
    else:
        bx, by, bw, bh = target_obb if target_obb is not None else _object_bounding_box(target)
        rx, ry, rw, rh = bx + x * bw, by + y * bh, w * bw, h * bh
    # A region with no width or no height, or less than none, shows nothing of what it masks.
    return (rx, ry, rw, rh) if (rw > 0.0 and rh > 0.0) else (rx, ry, 0.0, 0.0)


def _transformed_element_bounds(elem: Element) -> tuple[float, float, float, float]:
    bx, by, bw, bh = elem.bounds()
    tf = getattr(elem, "transform", None)
    if tf is None:
        return (bx, by, max(bw, 0.0), max(bh, 0.0))
    corners = ((bx, by), (bx + bw, by), (bx, by + bh), (bx + bw, by + bh))
    xs = [tf.a * x + tf.c * y + tf.e for x, y in corners]
    ys = [tf.b * x + tf.d * y + tf.f for x, y in corners]
    x0, y0 = min(xs), min(ys)
    return (x0, y0, max(max(xs) - x0, 0.0), max(max(ys) - y0, 0.0))


def _mask_layer_tokens(raw: str) -> tuple[list[str], bool]:
    """Split the first CSS `mask` layer into top-level tokens (splitting glued
    `url(#m)alpha` and `/`) and report whether a top-level comma followed."""
    s = _trim_svg_ws(_css_close_open_eof(_strip_css_comments(raw)))
    if not s:
        return [], False
    depth = 0
    in_q: str | None = None
    tok: list[str] = []
    tokens: list[str] = []
    has_comma = False
    i = 0
    n = len(s)
    while i < n:
        ch = s[i]
        if in_q is not None:
            if ch == "\\" and i + 1 < n:
                tok.append(s[i:i + 2])
                i += 2
                continue
            if ch == in_q:
                in_q = None
            tok.append(ch)
        elif ch == "\\" and i + 1 < n:
            tok.append(s[i:i + 2])
            i += 2
            continue
        elif ch in ("'", '"'):
            in_q = ch
            tok.append(ch)
        elif ch == "(":
            depth += 1
            tok.append(ch)
        elif ch == ")":
            if depth > 0:
                depth -= 1
            tok.append(ch)
            if depth == 0:
                tokens.append("".join(tok))
                tok.clear()
        elif ch == "," and depth == 0:
            has_comma = True
            break
        elif ch == "/" and depth == 0:
            if tok:
                tokens.append("".join(tok))
                tok.clear()
            tokens.append("/")
        elif ch in _SVG_WS and depth == 0:
            if tok:
                tokens.append("".join(tok))
                tok.clear()
        else:
            tok.append(ch)
        i += 1
    if tok:
        tokens.append("".join(tok))
    return tokens, has_comma


_CSS_MASK_IMG_FUNCS = (
    "url(", "linear-gradient(", "radial-gradient(", "conic-gradient(",
    "repeating-linear-gradient(", "repeating-radial-gradient(",
    "repeating-conic-gradient(", "image-set(", "cross-fade(", "element(", "image(",
)
_CSS_MASK_MODES = frozenset({"alpha", "luminance", "match-source"})
_CSS_MASK_COMPS = frozenset({"add", "subtract", "intersect", "exclude"})
_CSS_MASK_REPEATS = frozenset({"repeat-x", "repeat-y", "repeat", "space", "round", "no-repeat"})
_CSS_MASK_BOXES = frozenset({
    "content-box", "padding-box", "border-box", "fill-box", "stroke-box",
    "view-box", "no-clip",
})
_CSS_MASK_POS_SIZE = frozenset({"left", "right", "top", "bottom", "center", "auto", "cover", "contain", "/"})
_CSS_MASK_MATH_FUNCS = ("calc(", "min(", "max(", "clamp(")
_CSS_TEXT_TRANSFORM_WORDS = frozenset({
    "none", "uppercase", "lowercase", "capitalize", "full-width", "full-size-kana",
})


def _css_mask_is_len_pct(tok: str, allow_unitless: bool = False) -> bool:
    low = _ascii_lower(tok)
    if any(low.startswith(f) and low.endswith(")") for f in _CSS_MASK_MATH_FUNCS):
        if allow_unitless:
            return True
        return _eval_css_calc(low, mode="length", whole=100.0, font=16.0, root_font=16.0, root_vw=100.0, root_vh=100.0, allow_unitless=False, allow_pct=True) is not None
    i = 0
    n = len(low)
    if i < n and low[i] in "+-":
        i += 1
    int_dig = False
    while i < n and "0" <= low[i] <= "9":
        int_dig = True
        i += 1
    frac_dig = False
    if i < n and low[i] == ".":
        i += 1
        while i < n and "0" <= low[i] <= "9":
            frac_dig = True
            i += 1
        if not frac_dig:
            return False
    if not (int_dig or frac_dig):
        return False
    if i < n and low[i] == "e":
        j = i + 1
        if j < n and low[j] in "+-":
            j += 1
        k = j
        while k < n and "0" <= low[k] <= "9":
            k += 1
        if k > j:
            i = k
    unit = low[i:]
    if unit == "":
        if allow_unitless:
            return True
        try:
            return float(low[:i]) == 0.0
        except ValueError:
            return False
    return unit in (
        "%", "px", "pt", "pc", "mm", "cm", "in", "q",
        "em", "ex", "rem", "ch", "cap", "ic", "lh", "rlh",
        "vw", "vh", "vi", "vb", "vmin", "vmax",
        "svw", "svh", "lvw", "lvh", "dvw", "dvh",
        "cqw", "cqh", "cqi", "cqb", "cqmin", "cqmax",
    )


def _css_mask_is_neg_len(tok: str) -> bool:
    low = _ascii_lower(tok)
    if not low.startswith("-"):
        return False
    i = 1
    n = len(low)
    while i < n and ("0" <= low[i] <= "9" or low[i] == "."):
        i += 1
    if i < n and low[i] == "e":
        j = i + 1
        if j < n and low[j] in "+-":
            j += 1
        k = j
        while k < n and "0" <= low[k] <= "9":
            k += 1
        if k > j:
            i = k
    try:
        return float(low[:i]) < 0.0
    except ValueError:
        return False


def _clip_path_url_id(raw: str) -> str | None:
    """Extract `#id` only when `raw` is a valid bare `url(...)` `clip-path`."""
    if not _is_valid_css_clip_path(raw):
        return None
    return _paint_url_id(raw)


_CSS_CLIP_BOX_WORDS: frozenset[str] = frozenset({
    "border-box", "padding-box", "content-box", "margin-box",
    "fill-box", "stroke-box", "view-box",
})
_CSS_CLIP_SHAPE_FUNCS: tuple[str, ...] = (
    "path(", "circle(", "ellipse(", "inset(", "polygon(", "rect(", "xywh(", "shape(",
)


def _is_valid_css_clip_path(raw: str) -> bool:
    """Validate CSS Masking Level 1 `clip-path` (`none | <clip-source> | [ <basic-shape> || <geometry-box> ]`).
    A `url(...)` is valid only alone (never paired with a box, shape, second url, or comma list)."""
    s = _trim_svg_ws(_css_close_open_eof(_strip_css_comments(raw)))
    if not s:
        return False
    if _ascii_lower(s) == "none":
        return True
    # Check balanced parens/quotes and reject any top-level comma
    depth = 0
    in_q: str | None = None
    i = 0
    n = len(s)
    while i < n:
        ch = s[i]
        if in_q is not None:
            if ch == "\\" and i + 1 < n:
                i += 2
                continue
            if ch == in_q:
                in_q = None
        elif ch == "\\" and i + 1 < n:
            i += 2
            continue
        elif ch in ("'", '"'):
            in_q = ch
        elif ch == "(":
            depth += 1
        elif ch == ")":
            if depth == 0:
                return False
            depth -= 1
        elif ch == "," and depth == 0:
            return False
        i += 1
    if depth != 0 or in_q is not None:
        return False
    toks, _ = _mask_layer_tokens(s)
    if not toks:
        return False
    if len(toks) == 1 and _ascii_lower(toks[0]).startswith("url(") and toks[0].endswith(")"):
        return True
    if len(toks) > 2:
        return False
    n_box = 0
    n_shape = 0
    for t in toks:
        low = _ascii_lower(t)
        if low in _CSS_CLIP_BOX_WORDS:
            n_box += 1
            if n_box > 1:
                return False
        elif any(low.startswith(f) for f in _CSS_CLIP_SHAPE_FUNCS) and t.endswith(")"):
            n_shape += 1
            if n_shape > 1:
                return False
        else:
            return False
    return True


def _is_valid_css_mask_value(raw: str, allow_unitless: bool = False) -> bool:
    """Validate CSS Masking Level 1 `mask` shorthand (rejecting duplicate mode
    keywords, unknown tokens, unbalanced parens/quotes, empty comma layers,
    invalid `<position>/<bg-size>` clauses, `repeat-x repeat`, and unitless
    nonzero lengths in CSS — Items 281 & 287)."""
    s = _trim_svg_ws(_css_close_open_eof(_strip_css_comments(raw)))
    if not s:
        return False
    # Check balanced parens/quotes and split top-level commas
    layers: list[str] = []
    depth = 0
    in_q: str | None = None
    start = 0
    i = 0
    n = len(s)
    while i < n:
        ch = s[i]
        if in_q is not None:
            if ch == "\\" and i + 1 < n:
                i += 2
                continue
            if ch == in_q:
                in_q = None
        elif ch == "\\" and i + 1 < n:
            i += 2
            continue
        elif ch in ("'", '"'):
            in_q = ch
        elif ch == "(":
            depth += 1
        elif ch == ")":
            if depth == 0:
                return False
            depth -= 1
        elif ch == "," and depth == 0:
            layers.append(s[start:i])
            start = i + 1
        i += 1
    if depth != 0 or in_q is not None:
        return False
    layers.append(s[start:])
    pos_kw = ("left", "right", "top", "bottom", "center")
    for layer in layers:
        toks, _ = _mask_layer_tokens(layer)
        if not toks:
            return False
        n_ref = 0
        n_mode = 0
        n_comp = 0
        rep_toks: list[str] = []
        n_box = 0
        n_noclip = 0
        pos_toks: list[str] = []
        size_toks: list[str] = []
        seen_slash = False
        in_pos_size = False
        pos_size_closed = False
        for t in toks:
            low = _ascii_lower(t)
            is_pos_size_tok = (
                low == "/"
                or low in pos_kw
                or low in ("auto", "cover", "contain")
                or _css_mask_is_len_pct(t, allow_unitless)
            )
            if not is_pos_size_tok and in_pos_size:
                pos_size_closed = True
                in_pos_size = False
            if low == "none" or (any(low.startswith(f) for f in _CSS_MASK_IMG_FUNCS) and t.endswith(")")):
                n_ref += 1
                if n_ref > 1:
                    return False
            elif low in _CSS_MASK_MODES:
                n_mode += 1
                if n_mode > 1:
                    return False
            elif low in _CSS_MASK_COMPS:
                n_comp += 1
                if n_comp > 1:
                    return False
            elif low in _CSS_MASK_REPEATS:
                rep_toks.append(low)
                if len(rep_toks) > 2:
                    return False
            elif low in _CSS_MASK_BOXES:
                n_box += 1
                if n_box > 2:
                    return False
                if low == "no-clip":
                    n_noclip += 1
                    if n_noclip > 1:
                        return False
            elif is_pos_size_tok:
                if pos_size_closed:
                    return False
                in_pos_size = True
                if low == "/":
                    if seen_slash or not pos_toks:
                        return False
                    seen_slash = True
                elif seen_slash:
                    if low in ("auto", "cover", "contain") or _css_mask_is_len_pct(t, allow_unitless):
                        size_toks.append(low)
                    else:
                        return False
                else:
                    if low in ("auto", "cover", "contain"):
                        return False
                    pos_toks.append(low)
            else:
                return False
        if rep_toks and ("repeat-x" in rep_toks or "repeat-y" in rep_toks) and len(rep_toks) > 1:
            return False
        if seen_slash:
            if not size_toks or len(size_toks) > 2:
                return False
            if ("cover" in size_toks or "contain" in size_toks) and len(size_toks) > 1:
                return False
            if any(w not in ("auto", "cover", "contain") and _css_mask_is_neg_len(w) for w in size_toks):
                return False
        if pos_toks:
            m = len(pos_toks)
            if m > 4:
                return False
            h_kw = ("left", "right")
            v_kw = ("top", "bottom")
            is_pos_len = lambda w: w not in pos_kw
            if m == 2:
                a, b = pos_toks
                ok2 = (
                    ((a in h_kw or a == "center" or is_pos_len(a)) and (b in v_kw or b == "center" or is_pos_len(b)))
                    or (a in v_kw and (b in h_kw or b == "center"))
                    or (a == "center" and b in h_kw)
                )
                if not ok2:
                    return False
            elif m == 3:
                a, b, c = pos_toks
                ok3 = (
                    (a in h_kw and is_pos_len(b) and (c in v_kw or c == "center"))
                    or (a in v_kw and is_pos_len(b) and (c in h_kw or c == "center"))
                    or ((a in h_kw or a == "center") and b in v_kw and is_pos_len(c))
                    or ((a in v_kw or a == "center") and b in h_kw and is_pos_len(c))
                )
                if not ok3:
                    return False
            elif m == 4:
                a, b, c, d = pos_toks
                ok4 = is_pos_len(b) and is_pos_len(d) and ((a in h_kw and c in v_kw) or (a in v_kw and c in h_kw))
                if not ok4:
                    return False
    return True


def _mask_shorthand_mode(raw: str) -> str | None:
    """Extract `alpha` / `luminance` / `match-source` from a valid CSS `mask` value."""
    if not _is_valid_css_mask_value(raw, allow_unitless=True):
        return None
    tokens, _ = _mask_layer_tokens(raw)
    for t in tokens:
        low = _ascii_lower(t)
        if low in _CSS_MASK_MODES:
            return low
    return None


def _mask_url_id(raw: str) -> str | None:
    """Extract the single local `#id` from the first valid CSS `mask` layer."""
    if not _is_valid_css_mask_value(raw, allow_unitless=True):
        return None
    tokens, _ = _mask_layer_tokens(raw)
    found: str | None = None
    for t in tokens:
        if _ascii_lower(t).startswith("url("):
            if found is not None:
                return None
            uid = _paint_url_id(t)
            if uid is None:
                return None
            found = uid
    return found


def _resolve_mask_node(
    mask_id: str,
    target: Element,
    force_disabled: bool = False,
    mask_mode: str | None = None,
    target_obb: tuple[float, float, float, float] | None = None,
) -> Mask | None:
    m_node = _ACTIVE_SAVED_MASKS.get(mask_id)
    if m_node is None or mask_id in _VISITING_MASKS:
        return None
    _VISITING_MASKS.add(mask_id)
    global _USER_UNIT_SCALE
    prev_scale = _USER_UNIT_SCALE
    try:
        if force_disabled or _is_jas_saved_mask(m_node):
            def _collect_jas_mask_children(node: ET.Element, out: list[Element]) -> None:
                for ch in node:
                    helper = _trim_svg_ws(ch.get("data-jas-mask-helper") or "")
                    if helper in ("ground", "bbox"):
                        continue
                    if helper in ("subtree", "unlink"):
                        _collect_jas_mask_children(ch, out)
                    else:
                        parsed = _parse_element(ch, {})
                        if parsed is not None:
                            out.append(parsed)

            children: list[Element] = []
            _collect_jas_mask_children(m_node, children)
            subtree: Element = children[0] if len(children) == 1 else Group(children=tuple(children))
            clip = _jas_get(m_node, "clip") != "false"
            invert = _jas_get(m_node, "invert") == "true"
            disabled = force_disabled or (_jas_get(m_node, "disabled") == "true")
            linked = _jas_get(m_node, "linked") != "false"
            unlink_tf = _parse_matrix_attr(m_node, f"{{{_JAS_NS}}}unlink-transform") or _parse_matrix_attr(m_node, "jas:unlink-transform")
            return Mask(subtree=subtree, clip=clip, invert=invert, disabled=disabled,
                        linked=linked, unlink_transform=unlink_tf)

        # External SVG `<mask>` (row 607 PR B). Per SVG 1.1 §14.4 (and verified
        # in Chrome), `<mask>` itself does not take a `transform` attribute;
        # child elements inside `<mask>` carry their own transforms.
        is_obb = m_node.get("maskContentUnits") == "objectBoundingBox"
        if is_obb:
            bx, by, bw, bh = target_obb if target_obb is not None else _object_bounding_box(target)
            if not (bw > 0.0 and bh > 0.0):
                return Mask(subtree=Group(children=()), clip=True, invert=False,
                            disabled=False, linked=True, unlink_transform=None)
            combined_tf: Transform | None = Transform(a=bw, b=0.0, c=0.0, d=bh, e=bx, f=by)
        else:
            combined_tf = None

        if mask_mode == "alpha":
            alpha_type = True
        elif mask_mode == "luminance":
            alpha_type = False
        else:
            alpha_type = _ascii_lower(_trim_svg_ws(m_node.get("mask-type") or "")) == "alpha"

        if is_obb:
            _USER_UNIT_SCALE = 1.0
        children = []
        for child in m_node:
            if _is_clip_child_hidden(child):
                continue
            parsed = _parse_element(child, {})
            if parsed is not None:
                children.append(_recolor_alpha_mask_element(parsed) if alpha_type else parsed)
        _USER_UNIT_SCALE = prev_scale

        if not children:
            subtree = Group(children=(), transform=combined_tf)
        elif len(children) == 1 and combined_tf is None:
            subtree = children[0]
        else:
            subtree = Group(children=tuple(children), transform=combined_tf)

        crop = _resolve_mask_crop_rect(m_node, target, target_obb)
        if crop is not None:
            rx, ry, rw, rh = crop
            sx, sy, sw, sh = _transformed_element_bounds(subtree)
            if rx > sx + 1e-3 or ry > sy + 1e-3 or rx + rw < sx + sw - 1e-3 or ry + rh < sy + sh - 1e-3:
                crop_mask = Mask(
                    subtree=Rect(x=rx, y=ry, width=rw, height=rh,
                                 fill=Fill(color=RgbColor(1.0, 1.0, 1.0, 1.0), opacity=1.0)),
                    clip=True, invert=False, disabled=False, linked=True, unlink_transform=None)
                subtree = _mask_outside(subtree, crop_mask)

        return Mask(subtree=subtree, clip=True, invert=False, disabled=False,
                    linked=True, unlink_transform=None)
    finally:
        _USER_UNIT_SCALE = prev_scale
        _VISITING_MASKS.discard(mask_id)


_VP_CLIP_ATTR = "data-jas-vp-clip"


def _clip_path_has_url(raw: str) -> bool:
    """Whether `raw` is a valid CSS `clip-path` whose value is a `url(...)`
    (including empty `url()`, missing `#id`, wrong target kind, or external URL)."""
    if not _is_valid_css_clip_path(raw):
        return False
    s = _trim_svg_ws(_css_close_open_eof(_strip_css_comments(raw)))
    return _ascii_lower(s).startswith("url(") and s.endswith(")")


def _mask_has_url(raw: str) -> bool:
    """Whether `raw` is a valid CSS `mask` value containing any `url(...)` layer."""
    if not _is_valid_css_mask_value(raw, allow_unitless=True):
        return False
    s = _trim_svg_ws(_strip_css_comments(raw))
    if not s or _ascii_lower(s) == "none":
        return False
    rest = s
    while rest:
        tokens, has_comma = _mask_layer_tokens(rest)
        if any(_ascii_lower(t).startswith("url(") and t.endswith(")") for t in tokens):
            return True
        if not has_comma:
            break
        # Advance past first top-level comma
        depth = 0
        in_q: str | None = None
        cut = len(rest)
        i = 0
        while i < len(rest):
            ch = rest[i]
            if in_q is not None:
                if ch == "\\" and i + 1 < len(rest):
                    i += 2
                    continue
                if ch == in_q:
                    in_q = None
            elif ch in ("'", '"'):
                in_q = ch
            elif ch == "(":
                depth += 1
            elif ch == ")":
                if depth > 0:
                    depth -= 1
            elif ch == "," and depth == 0:
                cut = i + 1
                break
            i += 1
        rest = rest[cut:]
    return False


def _elem_has_blending(elem: Element) -> bool:
    if getattr(elem, "blend_mode", BlendMode.NORMAL) != BlendMode.NORMAL:
        return True
    if isinstance(elem, (Group, Layer)):
        return any(_elem_has_blending(c) for c in elem.children)
    if isinstance(elem, TransformedElem):
        return _elem_has_blending(elem.child)
    return False


def _has_unresolved_bounds_elem(elem: Element) -> bool:
    if isinstance(elem, (ReferenceElem, RecordedElem, GeneratedElem, Text, TextPath)):
        return True
    if isinstance(elem, (Group, Layer)):
        return any(_has_unresolved_bounds_elem(c) for c in elem.children)
    if isinstance(elem, TransformedElem):
        return _has_unresolved_bounds_elem(elem.child)
    return False


def _resolve_vp_clip(node: ET.Element, elem: Element) -> Mask | None:
    raw = _trim_svg_ws(node.get(_VP_CLIP_ATTR) or "")
    if not raw:
        return None
    if raw == "empty":
        return Mask(
            subtree=Group(children=()),
            clip=True, invert=False, disabled=False, linked=True, unlink_transform=None,
        )
    parts = [p for p in re.split(r"[ \t\n\f\r]+", raw) if p]
    if len(parts) != 4:
        return None
    nums = [_parse_svg_number_strict(p) for p in parts]
    if any(v is None for v in nums):
        return None
    cx, cy, cw, ch = nums
    if not (cw > 0.0 and ch > 0.0):
        return None
    if _elem_has_blending(elem) and not _has_unresolved_bounds_elem(elem) and _element_fits_in_rect(elem, _pt(cx), _pt(cy), _pt(cw), _pt(ch)):
        return None
    rect = Rect(
        x=_pt(cx), y=_pt(cy), width=_pt(cw), height=_pt(ch),
        fill=Fill(color=RgbColor(1.0, 1.0, 1.0, 1.0), opacity=1.0), stroke=None,
    )
    return Mask(
        subtree=rect,
        clip=True, invert=False, disabled=False, linked=True, unlink_transform=None,
    )


def _apply_clip_and_mask_attrs(
    node: ET.Element,
    elem: Element,
    target_obb: tuple[float, float, float, float] | None = None,
) -> Element:
    styles = _inline_style_map(node)
    clip_val = styles.get("clip-path") or node.get("clip-path")
    explicit_clip: Mask | None = None
    if clip_val:
        cid = _clip_path_url_id(clip_val)
        if cid:
            explicit_clip = _resolve_clip_path(cid, elem, target_obb)
    vp_clip = _resolve_vp_clip(node, elem)
    if vp_clip is not None and explicit_clip is not None:
        clip_mask: Mask | None = dataclasses.replace(
            vp_clip, subtree=with_mask(vp_clip.subtree, explicit_clip)
        )
    else:
        clip_mask = vp_clip if vp_clip is not None else explicit_clip
    in_clip = bool(_VISITING_CLIPS)
    jas_mask_val = None if in_clip else _jas_get(node, "mask")
    std_mask_val = None if in_clip else (styles.get("mask") or node.get("mask"))
    saved_mask: Mask | None = None
    if jas_mask_val:
        mid = _paint_url_id(jas_mask_val)
        if mid:
            saved_mask = _resolve_mask_node(mid, elem, force_disabled=True, target_obb=target_obb)
    elif std_mask_val:
        mid = _mask_url_id(std_mask_val)
        if mid:
            raw_mm = _ascii_lower(_trim_svg_ws(node.get("mask-mode") or ""))
            mm = raw_mm if raw_mm in ("alpha", "luminance", "match-source") else None
            saved_mask = _resolve_mask_node(mid, elem, force_disabled=False, mask_mode=mm, target_obb=target_obb)
    if clip_mask is None and saved_mask is None:
        if (
            isinstance(elem, (Group, Layer))
            and not elem.isolated_blending
            and (
                (clip_val and _clip_path_has_url(clip_val))
                or (not jas_mask_val and std_mask_val and _mask_has_url(std_mask_val))
            )
        ):
            return dataclasses.replace(elem, isolated_blending=True)
        return elem
    if clip_mask is not None and saved_mask is None:
        return with_mask(elem, clip_mask)
    if clip_mask is None and saved_mask is not None:
        return with_mask(elem, saved_mask)
    # Both clip-path and mask on one element: inner element keeps its id and
    # wears the clip-path; outer Group has id=None and wears the mask,
    # transform, opacity, blend_mode, and visibility (SVG §14.4).
    t = elem.transform
    op = elem.opacity
    bm = elem.blend_mode
    vis = elem.visibility
    inner = dataclasses.replace(
        elem, transform=None, opacity=1.0, blend_mode=BlendMode.NORMAL,
        visibility=Visibility.PREVIEW, mask=clip_mask)
    return Group(children=(inner,), opacity=op, transform=t,
                 visibility=vis, blend_mode=bm, mask=saved_mask, id=None)


def _parse_element_with_obb(
    node: ET.Element, inherited: dict[str, str] | None = None
) -> tuple[Element, tuple[float, float, float, float] | None] | None:
    """Parse an SVG XML element alongside its import-time unstroked local AABB
    for parent `objectBoundingBox` resolution (counting `visibility="hidden"` /
    `"collapse"` while excluding `display="none"` and zero-size shapes)."""
    inh = inherited or {}
    parsed = _parse_element_body_with_obb(node, inh)
    if parsed is None:
        return None
    elem, own_aabb = parsed
    own_rect = _aabb_to_rect(own_aabb)
    elem = _apply_gradient_attrs(node, _resolve_node_paint(node, inh), elem, own_rect)
    mode, visibility = _blend_mode(node), _visibility(node)
    if mode != BlendMode.NORMAL or visibility != Visibility.PREVIEW:
        elem = dataclasses.replace(elem, blend_mode=mode, visibility=visibility)
    elem = _apply_clip_and_mask_attrs(node, elem, own_rect)
    counts = (
        getattr(elem, "visibility", Visibility.PREVIEW) != Visibility.INVISIBLE
        or node.get(_CSS_HIDDEN_ATTR) == "1"
    )
    return (elem, own_aabb if counts else None)


def _parse_element(node: ET.Element, inherited: dict[str, str] | None = None) -> Element | None:
    """Parse an SVG XML element into a document Element, blending and hidden as
    the node says (`_kept_attrs`)."""
    res = _parse_element_with_obb(node, inherited)
    return res[0] if res is not None else None


def _text_path_commands(node: ET.Element) -> tuple[PathCommand, ...]:
    """The path that a `<textPath>` runs along, with the `transform` of the path it names."""
    d = _parse_path_d(node.attrib["path"] if "path" in node.attrib else node.attrib.get("d", ""))
    path_tf_str = node.get(_TEXTPATH_TRANSFORM_ATTR)
    if path_tf_str and d:
        path_tf = _parse_transform_str(path_tf_str, scale_lengths=True)
        if path_tf is not None and all(
            math.isfinite(v)
            for v in (path_tf.a, path_tf.b, path_tf.c, path_tf.d, path_tf.e, path_tf.f)
        ):
            d = map_path_commands(d, path_tf)
    return d


def _target_aabb(target: str) -> tuple[float, float, float, float] | None:
    """The box of what a live copy points at, in the space the copy is written in: the
    original with its own transform. None where it points at nothing, or at itself."""
    if target in _TARGET_AABBS:
        return _TARGET_AABBS[target]
    _TARGET_AABBS[target] = None
    node = _ACTIVE_BY_ID.get(target)
    if node is None:
        return None
    parsed = _parse_element_with_obb(node)
    if parsed is not None and parsed[1] is not None:
        _TARGET_AABBS[target] = _transform_obb_aabb(parsed[1], getattr(parsed[0], "transform", None))
    return _TARGET_AABBS[target]


def _parse_element_body_with_obb(
    node: ET.Element, inherited: dict[str, str]
) -> tuple[Element, tuple[float, float, float, float] | None] | None:
    if _strip_ns(node.tag) != "g":
        elem = _parse_element_body(node, inherited)
        if elem is None:
            return None
        if isinstance(elem, ReferenceElem):
            return (elem, _transform_obb_aabb(_target_aabb(elem.target), elem.instance_transform))
        return (elem, _rect_to_aabb(_leaf_object_bbox(elem)))
    here = _resolve_node_paint(node, inherited)
    opacity = _parse_opacity(node)
    transform = _parse_transform(node)
    name = (node.get(f"{{{_INKSCAPE_NS}}}label")
            or node.get("inkscape:label"))
    if not name:
        for child in node:
            if _strip_ns(child.tag) == "title" and child.text:
                name = child.text
                break
    eid = node.get("id") or None
    locked = _jas_get(node, "locked") == "true"
    live = _kept_live(node, id=eid, name=name, locked=locked, opacity=opacity, transform=transform)
    if live is not None:
        # A kept live copy's objectBoundingBox is the box of what its `<g>`
        # holds in the file (as for a plain group), read once bottom-up.
        own_obb: tuple[float, float, float, float] | None = None
        for child in node:
            if _strip_ns(child.tag) == "title":
                continue
            pair = _parse_element_with_obb(child, {})
            if pair is not None and pair[1] is not None:
                own_obb = _union_aabb(
                    own_obb, _transform_obb_aabb(pair[1], getattr(pair[0], "transform", None))
                )
        return (live, own_obb)
    if node.get("data-jas-live") == "transformed":
        for child in node:
            if _strip_ns(child.tag) == "g" and child.get("data-jas-transformed-source") == "true":
                src_pairs = [
                    p for sc in child
                    if _strip_ns(sc.tag) != "title"
                    and (p := _parse_element_with_obb(sc, {})) is not None
                ]
                if len(src_pairs) == 1:
                    src_elem, src_obb = src_pairs[0]
                    mat = _parse_matrix_attr(node, "data-jas-matrix")
                    matrix = mat if mat is not None else (transform if transform is not None else Transform())
                    own = _parse_matrix_attr(node, "data-jas-own-transform")
                    if own is None:
                        own = transform
                    scale_strokes = node.get("data-jas-scale-strokes") == "true"
                    wrap_id = eid
                    if wrap_id is None and getattr(src_elem, "id", None) is not None:
                        wrap_id = src_elem.id
                        src_elem = dataclasses.replace(src_elem, id=None)
                    t_elem = TransformedElem(
                        child=src_elem,
                        matrix=matrix,
                        scale_strokes=scale_strokes,
                        id=wrap_id,
                        name=name,
                        opacity=opacity,
                        transform=own,
                        locked=locked,
                    )
                    own_obb = (
                        _transform_obb_aabb(_transform_obb_aabb(src_obb, src_elem.transform), matrix)
                        if src_obb is not None
                        else None
                    )
                    return (t_elem, own_obb)
                break
    children: list[Element] = []
    child_obbs: list[tuple[float, float, float, float] | None] = []
    worn_as_saved = []
    child_inherited = {} if node.get("data-jas-live") is not None else here
    for child in node:
        if _strip_ns(child.tag) == "title":
            continue
        pair = _parse_element_with_obb(child, child_inherited)
        if pair is not None:
            c_elem, c_obb = pair
            children.append(c_elem)
            child_obbs.append(c_obb)
            worn_as_saved.append(
                _parse_transform(child) if isinstance(c_elem, CompoundShape)
                else c_elem.transform)
    if node.get("data-jas-live") == "transformed" and len(children) == 1:
        mat = _parse_matrix_attr(node, "data-jas-matrix")
        if mat is not None:
            matrix = mat
            own = _parse_matrix_attr(node, "data-jas-own-transform")
        else:
            matrix = transform if transform is not None else Transform()
            own = None
        scale_strokes = node.get("data-jas-scale-strokes") == "true"
        wrap_child = children[0]
        wrap_id = eid
        if wrap_id is None and getattr(wrap_child, "id", None) is not None:
            wrap_id = wrap_child.id
            wrap_child = dataclasses.replace(wrap_child, id=None)
        t_elem = TransformedElem(
            child=wrap_child,
            matrix=matrix,
            scale_strokes=scale_strokes,
            id=wrap_id,
            name=name,
            opacity=opacity,
            transform=own,
            locked=locked,
        )
        c_obb = child_obbs[0]
        own_obb = (
            _transform_obb_aabb(_transform_obb_aabb(c_obb, children[0].transform), matrix)
            if c_obb is not None
            else None
        )
        return (t_elem, own_obb)
    if node.get("data-jas-live") == "compound_shape":
        op_str = node.get("data-jas-operation") or "union"
        operation = {
            "union": CompoundOperation.UNION,
            "subtract_front": CompoundOperation.SUBTRACT_FRONT,
            "intersection": CompoundOperation.INTERSECTION,
            "exclude": CompoundOperation.EXCLUDE,
        }.get(op_str, CompoundOperation.UNION)
        if not _says_current_compound_schema(node):
            transform = without_carried_transform(transform, worn_as_saved)
        cs = CompoundShape(
            operation=operation, operands=tuple(children), name=name,
            fill=_parse_fill(node), stroke=_parse_stroke(node),
            opacity=opacity, transform=transform, id=eid, locked=locked)
        return (cs, _compound_shape_obb(cs, child_obbs))
    own_obb: tuple[float, float, float, float] | None = None
    for c_elem, c_obb in zip(children, child_obbs):
        if c_obb is not None:
            own_obb = _union_aabb(own_obb, _transform_obb_aabb(c_obb, getattr(c_elem, "transform", None)))
    group_mode = (node.get(f"{{{_INKSCAPE_NS}}}groupmode")
                  or node.get("inkscape:groupmode"))
    label = node.get(f"{{{_INKSCAPE_NS}}}label") or node.get("inkscape:label")
    iso = _jas_get(node, "isolated-blending") == "true" or _isolation_isolate(node)
    ko = _jas_get(node, "knockout-group") == "true"
    if group_mode == "layer":
        return (Layer(children=tuple(children), name=label or "",
                      opacity=opacity, transform=transform, id=eid,
                      locked=locked, isolated_blending=iso, knockout_group=ko,
                      color=normalize_layer_color(_jas_get(node, "layer-color"))),
                own_obb)
    return (Group(children=tuple(children),
                  opacity=opacity, transform=transform,
                  name=name, id=eid,
                  locked=locked, isolated_blending=iso, knockout_group=ko),
            own_obb)


def _parse_element_body(node: ET.Element, inherited: dict[str, str]) -> Element | None:
    tag = _strip_ns(node.tag)
    here = _resolve_node_paint(node, inherited)
    if tag in ("rect", "circle", "ellipse", "polyline", "polygon", "path"):
        fill = _parse_fill(node, _effective_paint(here, "fill", "rgb(0,0,0)"))
        stroke = _parse_stroke(node, _effective_paint(here, "stroke", None))
    elif tag == "text":
        fill = _parse_text_fill(node, _effective_paint(here, "fill", "rgb(0,0,0)"))
        stroke = _parse_text_stroke(node, _effective_paint(here, "stroke", None))
    elif tag == "line":
        fill = None
        stroke = _parse_stroke(node, _effective_paint(here, "stroke", None))
    else:
        fill = _parse_fill(node)
        stroke = _parse_stroke(node)
    opacity = _parse_opacity(node)
    transform = _parse_transform(node)
    # User-visible name from inkscape:label (preferred) or <title> child.
    name = (node.get(f"{{{_INKSCAPE_NS}}}label")
            or node.get("inkscape:label"))
    if not name:
        for child in node:
            if _strip_ns(child.tag) == "title" and child.text:
                name = child.text
                break
    # Stable element identity from the standard SVG `id` attribute
    # (absent -> None). Reading a foreign id is fine. Mirrors `name`.
    eid = node.get("id") or None
    # The workspace-private lock flag (`_id_lock_attrs`). Only the exact
    # string "true" locks: a foreign or malformed value must not silently
    # protect artwork the artist never protected. Mirrors the Rust
    # `parse_common`.
    locked = _jas_get(node, "locked") == "true"

    if tag == "line":
        return Line(
            x1=_pt(_safe_float(node.get("x1"))),
            y1=_pt(_safe_float(node.get("y1"))),
            x2=_pt(_safe_float(node.get("x2"))),
            y2=_pt(_safe_float(node.get("y2"))),
            stroke=stroke,
            width_points=_parse_width_points(_jas_get(node, "width-points") or ""),
            opacity=opacity, transform=transform,
            name=name, id=eid, locked=locked)

    def paired_radii() -> tuple[float, float]:
        def opt_r(attr: str) -> float | None:
            return _parse_svg_number(node.get(attr))

        rx_raw, ry_raw = opt_r("rx"), opt_r("ry")
        if rx_raw is not None and node.get("ry") is None:
            ry_raw = rx_raw
        elif ry_raw is not None and node.get("rx") is None:
            rx_raw = ry_raw
        return (_pt(rx_raw or 0.0), _pt(ry_raw or 0.0))

    if tag == "rect":
        rx, ry = paired_radii()
        return Rect(
            x=_pt(_safe_float(node.get("x"))),
            y=_pt(_safe_float(node.get("y"))),
            width=_pt(_safe_float(node.get("width"))),
            height=_pt(_safe_float(node.get("height"))),
            rx=rx,
            ry=ry,
            fill=fill, stroke=stroke, opacity=opacity, transform=transform,
            name=name, id=eid, locked=locked)

    if tag == "circle":
        # ONE ROUND KIND (JYH, 2026-07-30): `<circle r>` is an ellipse whose
        # radii are equal. The writer re-derives the tag from rx == ry.
        r = _pt(_safe_float(node.get("r")))
        return Ellipse(
            cx=_pt(_safe_float(node.get("cx"))),
            cy=_pt(_safe_float(node.get("cy"))),
            rx=r, ry=r,
            fill=fill, stroke=stroke, opacity=opacity, transform=transform,
            name=name, id=eid, locked=locked)

    if tag == "ellipse":
        rx, ry = paired_radii()
        return Ellipse(
            cx=_pt(_safe_float(node.get("cx"))),
            cy=_pt(_safe_float(node.get("cy"))),
            rx=rx,
            ry=ry,
            fill=fill, stroke=stroke, opacity=opacity, transform=transform,
            name=name, id=eid, locked=locked)

    if tag in ("polyline", "polygon"):
        pts = _parse_points(node.get("points", ""))
        if node.get("fill-rule") == "evenodd":
            cmds: list[PathCommand] = []
            if pts:
                cmds.append(MoveTo(pts[0][0], pts[0][1]))
                for px_pt, py_pt in pts[1:]:
                    cmds.append(LineTo(px_pt, py_pt))
                if tag == "polygon":
                    cmds.append(ClosePath())
            return Path(d=tuple(cmds), fill=fill, stroke=stroke,
                        opacity=opacity, transform=transform,
                        fill_rule=FillRule.EVENODD,
                        name=name, id=eid, locked=locked)
        if tag == "polyline":
            return Polyline(points=pts, fill=fill, stroke=stroke,
                            opacity=opacity, transform=transform,
                            name=name, id=eid, locked=locked)
        return Polygon(points=pts, fill=fill, stroke=stroke,
                       opacity=opacity, transform=transform,
                       name=name, id=eid, locked=locked)

    if tag == "path":
        d = _parse_path_d(node.get("d", ""))
        # Namespace-qualified first: a file that declares xmlns:jas (every
        # file this writer produces with the attribute) parses it as
        # {urn:jas:1}tool-origin, and the literal name matched nothing.
        tool_origin = (node.get(f"{{{_JAS_NS}}}tool-origin")
                       or node.get("jas:tool-origin"))
        # The stroke profile (`_stroke_profile_attrs`). ElementTree has
        # already unescaped the values, so the overrides' JSON comes back as
        # written.
        brush = _jas_get(node, "stroke-brush") or None
        brush_overrides = _jas_get(node, "stroke-brush-overrides") or None
        return Path(d=d, fill=fill, stroke=stroke,
                    width_points=_parse_width_points(_jas_get(node, "width-points") or ""),
                    opacity=opacity, transform=transform,
                    tool_origin=tool_origin,
                    stroke_brush=brush, stroke_brush_overrides=brush_overrides,
                    fill_rule=(FillRule.EVENODD if node.get("fill-rule") == "evenodd"
                               else FillRule.NONZERO),
                    name=name, id=eid, locked=locked)

    if tag == "text":
        ff = _family_from_css(node.get("font-family", "sans-serif"))
        fs_px = _parse_svg_font_size(node.get("font-size"), 16.0)
        if fs_px is None:
            fs_px = 16.0
        fs = _pt(fs_px)
        fw = node.get("font-weight", "normal")
        fst = node.get("font-style", "normal")
        td = node.get("text-decoration", "none")
        tt = node.get("text-transform", "")
        fv = node.get("font-variant", "")
        bs = node.get("baseline-shift", "")
        lh = node.get("line-height", "")
        ls = node.get("letter-spacing", "")
        lang = (node.get("{http://www.w3.org/XML/1998/namespace}lang")
                or node.get("xml:lang")
                or node.get("lang")
                or "")
        aa = _jas_get(node, "aa-mode") or ""
        rotate = node.get("rotate", "")
        hs = node.get("horizontal-scale", "")
        vs = node.get("vertical-scale", "")
        kern = _jas_get(node, "kerning-mode") or ""
        if _jas_get(node, "lines") is not None:
            _take_places_away(node)
        # Check for <textPath> child
        for child in node:
            ctag = _strip_ns(child.tag)
            if ctag == "textPath":
                d = _text_path_commands(child)
                if child.get("side") == "right" and d:
                    d = _reverse_path_commands(d)
                # Prefer <tspan> children inside the <textPath>; fall
                # back to flat string content when none are present.
                tp_tspans = _collect_tspan_children(child, parent_px=fs_px, parent_stroke=stroke)
                tp_content = (
                    "".join(t.content for t in tp_tspans)
                    if tp_tspans else (child.text or "")
                )
                # A share of the path's length. This app writes a percentage;
                # an SVG file may give a distance along the path (bare user
                # units or an absolute length), scaled by the referenced
                # path's `pathLength` when present, matching Rust and Swift.
                offset_str = _trim_svg_ws(child.get("startOffset") or "0")
                total_len: float | None = None
                if offset_str.endswith("%"):
                    start_offset = (_parse_svg_number_strict(offset_str[:-1]) or 0.0) / 100.0
                else:
                    along_px = _absolute_length_px(offset_str)
                    along_u = along_px if along_px is not None else 0.0
                    raw_pl = child.get(_TEXTPATH_PATH_LENGTH_ATTR)
                    pl = (
                        _parse_svg_number_strict(_trim_svg_ws(raw_pl))
                        if raw_pl is not None else None
                    )
                    if raw_pl is not None and (pl is None or not math.isfinite(pl) or pl == 0.0):
                        if along_u != 0.0:
                            return None
                        start_offset = 0.0
                    elif raw_pl is not None and pl is not None and pl > 0.0:
                        total_len = path_length(d)
                        if total_len > 0.0:
                            start_offset = along_u / pl
                            if not math.isfinite(start_offset):
                                return None
                        else:
                            start_offset = 0.0
                    else:
                        along = _pt(along_u)
                        total_len = path_length(d)
                        start_offset = (along / total_len) if total_len > 0.0 else 0.0
                extra_raw = child.get(_TEXTPATH_EXTRA_OFFSET_ATTR)
                if extra_raw is not None:
                    extra_px = _parse_svg_number_strict(_trim_svg_ws(extra_raw))
                    if extra_px is not None and math.isfinite(extra_px) and extra_px != 0.0:
                        if total_len is None:
                            total_len = path_length(d)
                        if total_len > 0.0:
                            start_offset += _pt(extra_px) / total_len
                tp = TextPath(
                    d=d, content=tp_content, start_offset=start_offset,
                    font_family=ff, font_size=fs,
                    font_weight=fw, font_style=fst, text_decoration=td,
                    text_transform=tt, font_variant=fv, baseline_shift=bs,
                    line_height=lh, letter_spacing=ls, xml_lang=lang,
                    aa_mode=aa, rotate=rotate, horizontal_scale=hs,
                    vertical_scale=vs, kerning=kern,
                    text_anchor=_text_anchor_from_attr(node.get("text-anchor")),
                    fill=fill, stroke=stroke, opacity=opacity, transform=transform,
                    name=name, id=eid, locked=locked)
                if tp_tspans:
                    # Override the seeded-from-content tspans with the
                    # parsed children so per-range overrides survive.
                    tp = dataclasses.replace(tp, tspans=tp_tspans)
                return tp
        tspan_children = _collect_tspan_children(node, parent_px=fs_px, parent_stroke=stroke)
        if tspan_children:
            content = "".join(t.content for t in tspan_children)
        else:
            content = node.text or ""
        tw = 0.0
        style = node.get("style", "")
        if style:
            import re
            m = re.search(r"inline-size:[ \t\n\f\r]*([0-9.]+)px", style)
            if m:
                v = _parse_svg_number_strict(m.group(1))
                if v is not None:
                    tw = _pt(v)
        # A file that does not say the box's height (none did before
        # 2026-12-18, nor does another program's) gets room for its letters.
        th = 0.0
        if tw > 0:
            th = _pt(_safe_float(_jas_get(node, "box-height") or "0"))
            if not (math.isfinite(th) and th > 0):
                lines = max(1, math.ceil(len(content) * fs * APPROX_CHAR_WIDTH_FACTOR / tw))
                th = lines * fs * 1.2
        # SVG `y` is the baseline of the first line; convert it to the
        # layout-box top by subtracting the ascent (0.8 * fs).
        svg_y = _pt(_safe_float(node.get("y")))
        t = Text(
            x=_pt(_safe_float(node.get("x"))),
            y=svg_y - fs * 0.8,
            content=content, font_family=ff, font_size=fs,
            font_weight=fw, font_style=fst, text_decoration=td,
            text_transform=tt, font_variant=fv, baseline_shift=bs,
            line_height=lh, letter_spacing=ls, xml_lang=lang,
            aa_mode=aa, rotate=rotate, horizontal_scale=hs,
            vertical_scale=vs, kerning=kern,
            text_anchor=_text_anchor_from_attr(node.get("text-anchor")),
            width=tw, height=th,
            fill=fill, stroke=stroke, opacity=opacity, transform=transform,
            id=eid, name=name, locked=locked)
        if tspan_children:
            t = dataclasses.replace(t, tspans=tspan_children)
        return t

    if tag == "use":
        # Native SVG <use href="#id"> imports as a live reference
        # (F-svg-use: any <use> becomes a reference). The reference's
        # own id/opacity/transform came from the common attrs above;
        # href (xlink:href fallback) names the target, '#' stripped.
        if "href" in node.attrib:
            href = node.attrib["href"]
        elif f"{{{_XLINK_NS}}}href" in node.attrib:
            href = node.attrib[f"{{{_XLINK_NS}}}href"]
        else:
            href = node.attrib.get("xlink:href", "")
        target = _link_fragment_id(href) or ""
        # Symbols P4: the instance transform field rides
        # data-jas-instance-transform (same matrix format as the render CTM
        # attr; e/f are px on the wire, pt in the model). SYMBOLS.md §4 / F2.
        return ReferenceElem(
            target=target, id=eid, name=name, locked=locked,
            opacity=opacity, transform=transform,
            instance_transform=_parse_matrix_attr(
                node, "data-jas-instance-transform"))

    if tag == "title":
        return None  # parent reads as the name

    return None


def _jas_get(node: ET.Element, name: str) -> str | None:
    """A ``jas:``-namespaced attribute. Qualified first: a file that declares
    ``xmlns:jas`` (every file this writer produces with one) parses it as
    ``{urn:jas:1}name``, and the literal ``jas:name`` matches only a file
    parsed without the declaration. Unlike ``_attr_get`` it never falls back
    to the BARE name, so a foreign ``locked="true"`` cannot lock anything."""
    v = node.get(f"{{{_JAS_NS}}}{name}")
    return v if v is not None else node.get("jas:" + name)


def _parse_width_points(s: str) -> tuple:
    """``t,left,right`` triples, space-separated. A row with a fourth field is
    from a newer writer and is REFUSED rather than read as three of four; an
    unparseable row is dropped. Mirrors the Rust ``parse_width_points``."""
    out = []
    for triple in re.split(r"[ \t\n\f\r]+", s):
        if not triple:
            continue
        parts = triple.split(",")
        if len(parts) != 3:
            continue
        t = _parse_svg_number_strict(parts[0])
        left = _parse_svg_number_strict(parts[1])
        right = _parse_svg_number_strict(parts[2])
        if t is None or left is None or right is None:
            continue
        out.append(StrokeWidthPoint(t=t, width_left=left, width_right=right))
    return tuple(out)


def _attr_get(node: ET.Element, name: str) -> str | None:
    """Try the bare attribute name first; fall back to a `jas:`-prefixed
    or {jas-namespace}-qualified variant for files written by
    namespace-aware writers."""
    v = node.get(name)
    if v is not None:
        return v
    v = node.get("jas:" + name)
    if v is not None:
        return v
    return node.get(f"{{{_JAS_NS}}}{name}")


def _parse_bool_attr(node: ET.Element, name: str, default: bool) -> bool:
    v = _attr_get(node, name)
    if v is None:
        return default
    if v in ("true", "1", "yes"):
        return True
    if v in ("false", "0", "no"):
        return False
    return default


def _parse_float_attr(node: ET.Element, name: str, default: float) -> float:
    return _safe_float(_attr_get(node, name), default)


def _parse_int_attr(node: ET.Element, name: str, default: int) -> int:
    v = _attr_get(node, name)
    if v is None:
        return default
    try:
        return int(v)
    except (ValueError, TypeError):
        return default


def _parse_document_setup_node(node: ET.Element):
    from document.document_setup import DocumentSetup
    from document.print_preferences import FlattenerPreset, _enum_from_string
    d = DocumentSetup()
    return DocumentSetup(
        bleed_top=_parse_float_attr(node, "bleed-top", d.bleed_top),
        bleed_right=_parse_float_attr(node, "bleed-right", d.bleed_right),
        bleed_bottom=_parse_float_attr(node, "bleed-bottom", d.bleed_bottom),
        bleed_left=_parse_float_attr(node, "bleed-left", d.bleed_left),
        bleed_uniform=_parse_bool_attr(node, "bleed-uniform", d.bleed_uniform),
        show_images_outline=_parse_bool_attr(
            node, "show-images-outline", d.show_images_outline),
        highlight_substituted_glyphs=_parse_bool_attr(
            node, "highlight-substituted-glyphs", d.highlight_substituted_glyphs),
        grid_size=_parse_float_attr(node, "grid-size", d.grid_size),
        grid_color=_attr_get(node, "grid-color") or d.grid_color,
        paper_color=_attr_get(node, "paper-color") or d.paper_color,
        simulate_colored_paper=_parse_bool_attr(
            node, "simulate-colored-paper", d.simulate_colored_paper),
        transparency_flattener_preset=_enum_from_string(
            FlattenerPreset, _attr_get(node, "transparency-flattener-preset") or "",
            d.transparency_flattener_preset),
        discard_white_overprint=_parse_bool_attr(
            node, "discard-white-overprint", d.discard_white_overprint),
        page_isolated_blending=_parse_bool_attr(
            node, "page-isolated-blending", d.page_isolated_blending),
        page_knockout_group=_parse_bool_attr(
            node, "page-knockout-group", d.page_knockout_group),
    )


def _parse_advanced_node(node: ET.Element):
    from document.print_preferences import (
        Advanced, FlattenerPreset, _enum_from_string,
    )
    d = Advanced()
    return Advanced(
        print_as_bitmap=_parse_bool_attr(
            node, "print-as-bitmap", d.print_as_bitmap),
        overprint_flattener_preset=_enum_from_string(
            FlattenerPreset, _attr_get(node, "overprint-flattener-preset") or "",
            d.overprint_flattener_preset),
    )


def _parse_color_management_node(node: ET.Element):
    from document.print_preferences import (
        ColorManagement, ColorHandling, RenderingIntent, _enum_from_string,
    )
    d = ColorManagement()
    return ColorManagement(
        document_profile=_attr_get(node, "document-profile") or d.document_profile,
        color_handling=_enum_from_string(
            ColorHandling, _attr_get(node, "color-handling") or "", d.color_handling),
        printer_profile=_attr_get(node, "printer-profile") or d.printer_profile,
        rendering_intent=_enum_from_string(
            RenderingIntent, _attr_get(node, "rendering-intent") or "", d.rendering_intent),
        preserve_rgb_numbers=_parse_bool_attr(
            node, "preserve-rgb-numbers", d.preserve_rgb_numbers),
    )


def _parse_graphics_node(node: ET.Element):
    from document.print_preferences import (
        Graphics, FontDownload, PostScriptLevel, DataFormat,
        _enum_from_string,
    )
    d = Graphics()
    return Graphics(
        flatness=_parse_float_attr(node, "flatness", d.flatness),
        font_download=_enum_from_string(
            FontDownload, _attr_get(node, "font-download") or "", d.font_download),
        postscript_level=_enum_from_string(
            PostScriptLevel, _attr_get(node, "postscript-level") or "", d.postscript_level),
        data_format=_enum_from_string(
            DataFormat, _attr_get(node, "data-format") or "", d.data_format),
        compatible_gradient_printing=_parse_bool_attr(
            node, "compatible-gradient-printing", d.compatible_gradient_printing),
        raster_effects_resolution=_parse_float_attr(
            node, "raster-effects-resolution", d.raster_effects_resolution),
    )


def _parse_ink_override_node(node: ET.Element):
    from document.print_preferences import (
        InkOverride, DotShape, _enum_from_string,
    )
    return InkOverride(
        name=_attr_get(node, "name") or "",
        print=_parse_bool_attr(node, "print", True),
        frequency=_parse_float_attr(node, "frequency", 75.0),
        angle=_parse_float_attr(node, "angle", 45.0),
        dot_shape=_enum_from_string(
            DotShape, _attr_get(node, "dot-shape") or "", DotShape.ROUND),
    )


def _parse_output_node(node: ET.Element):
    from document.print_preferences import (
        Output, OutputMode, Emulsion, ImagePolarity, _enum_from_string,
    )
    d = Output()
    inks: list = []
    for child in node:
        if _strip_ns(child.tag) == "ink":
            inks.append(_parse_ink_override_node(child))
    inks_tuple = tuple(inks) if inks else d.inks
    return Output(
        mode=_enum_from_string(
            OutputMode, _attr_get(node, "mode") or "", d.mode),
        emulsion=_enum_from_string(
            Emulsion, _attr_get(node, "emulsion") or "", d.emulsion),
        image_polarity=_enum_from_string(
            ImagePolarity, _attr_get(node, "image-polarity") or "", d.image_polarity),
        printer_resolution=_attr_get(node, "printer-resolution") or d.printer_resolution,
        convert_spot_to_process=_parse_bool_attr(
            node, "convert-spot-to-process", d.convert_spot_to_process),
        overprint_black=_parse_bool_attr(node, "overprint-black", d.overprint_black),
        inks=inks_tuple,
    )


def _parse_marks_and_bleed_node(node: ET.Element):
    from document.print_preferences import (
        MarksAndBleed, PrinterMarkType, _enum_from_string,
    )
    d = MarksAndBleed()
    return MarksAndBleed(
        all_printer_marks=_parse_bool_attr(
            node, "all-printer-marks", d.all_printer_marks),
        trim_marks=_parse_bool_attr(node, "trim-marks", d.trim_marks),
        registration_marks=_parse_bool_attr(
            node, "registration-marks", d.registration_marks),
        color_bars=_parse_bool_attr(node, "color-bars", d.color_bars),
        page_information=_parse_bool_attr(
            node, "page-information", d.page_information),
        printer_mark_type=_enum_from_string(
            PrinterMarkType,
            _attr_get(node, "printer-mark-type") or "",
            d.printer_mark_type),
        trim_mark_weight=_parse_float_attr(
            node, "trim-mark-weight", d.trim_mark_weight),
        mark_offset=_parse_float_attr(node, "mark-offset", d.mark_offset),
        use_document_bleed=_parse_bool_attr(
            node, "use-document-bleed", d.use_document_bleed),
        bleed_top=_parse_float_attr(node, "bleed-top", d.bleed_top),
        bleed_right=_parse_float_attr(node, "bleed-right", d.bleed_right),
        bleed_bottom=_parse_float_attr(node, "bleed-bottom", d.bleed_bottom),
        bleed_left=_parse_float_attr(node, "bleed-left", d.bleed_left),
    )


def _parse_print_preferences_node(node: ET.Element):
    from document.print_preferences import (
        PrintPreferences, MarksAndBleed, Output, Graphics, ColorManagement, Advanced,
        ArtboardRangeMode, MediaSize, Orientation, PrintLayers, ScalingMode,
        _enum_from_string,
    )
    d = PrintPreferences()
    mab = MarksAndBleed()
    output = Output()
    graphics = Graphics()
    color_management = ColorManagement()
    advanced = Advanced()
    for child in node:
        tag = _strip_ns(child.tag)
        if tag == "marks-and-bleed":
            mab = _parse_marks_and_bleed_node(child)
        elif tag == "output":
            output = _parse_output_node(child)
        elif tag == "graphics":
            graphics = _parse_graphics_node(child)
        elif tag == "color-management":
            color_management = _parse_color_management_node(child)
        elif tag == "advanced":
            advanced = _parse_advanced_node(child)
    return PrintPreferences(
        preset_name=_attr_get(node, "preset-name") or d.preset_name,
        printer_name=_attr_get(node, "printer-name"),
        copies=_parse_int_attr(node, "copies", d.copies),
        collate=_parse_bool_attr(node, "collate", d.collate),
        reverse_order=_parse_bool_attr(node, "reverse-order", d.reverse_order),
        artboard_range_mode=_enum_from_string(
            ArtboardRangeMode,
            _attr_get(node, "artboard-range-mode") or "", d.artboard_range_mode),
        artboard_range=_attr_get(node, "artboard-range") or d.artboard_range,
        ignore_artboards=_parse_bool_attr(
            node, "ignore-artboards", d.ignore_artboards),
        skip_blank_artboards=_parse_bool_attr(
            node, "skip-blank-artboards", d.skip_blank_artboards),
        media_size=_enum_from_string(
            MediaSize, _attr_get(node, "media-size") or "", d.media_size),
        media_width=_parse_float_attr(node, "media-width", d.media_width),
        media_height=_parse_float_attr(node, "media-height", d.media_height),
        orientation=_enum_from_string(
            Orientation, _attr_get(node, "orientation") or "", d.orientation),
        auto_rotate=_parse_bool_attr(node, "auto-rotate", d.auto_rotate),
        transverse=_parse_bool_attr(node, "transverse", d.transverse),
        print_layers=_enum_from_string(
            PrintLayers, _attr_get(node, "print-layers") or "", d.print_layers),
        placement_x=_parse_float_attr(node, "placement-x", d.placement_x),
        placement_y=_parse_float_attr(node, "placement-y", d.placement_y),
        scaling_mode=_enum_from_string(
            ScalingMode, _attr_get(node, "scaling-mode") or "", d.scaling_mode),
        custom_scale=_parse_float_attr(node, "custom-scale", d.custom_scale),
        tile_overlap_h=_parse_float_attr(node, "tile-overlap-h", d.tile_overlap_h),
        tile_overlap_v=_parse_float_attr(node, "tile-overlap-v", d.tile_overlap_v),
        tile_range=_attr_get(node, "tile-range") or d.tile_range,
        marks_and_bleed=mab,
        output=output,
        graphics=graphics,
        color_management=color_management,
        advanced=advanced,
    )


def _parse_jas_print_blocks(root: ET.Element):
    """Walk the root for <sodipodi:namedview> children and pull
    <jas:document-setup> / <jas:print-preferences> attributes out.
    Returns (DocumentSetup, PrintPreferences) — defaults when neither
    block is present."""
    from document.document_setup import DocumentSetup
    from document.print_preferences import PrintPreferences
    setup = DocumentSetup()
    prefs = PrintPreferences()
    for child in root:
        if _strip_ns(child.tag) != "namedview":
            continue
        for sub in child:
            t = _strip_ns(sub.tag)
            if t == "document-setup":
                setup = _parse_document_setup_node(sub)
            elif t == "print-preferences":
                prefs = _parse_print_preferences_node(sub)
    return setup, prefs


def _parse_artboards(root: ET.Element):
    """Parse ``<inkscape:page>`` children of any top-level
    ``<sodipodi:namedview>`` into Artboards. Per the writer side,
    x/y/width/height are stored in px and converted back to internal pt units
    here. ``inkscape:label`` carries the user-visible name, falling back to the
    id when absent. What an artboard says of itself beyond a page is in ``jas:``
    attributes, each absent at its default. Returns ``()`` when no namedview / pages are present.
    Mirrors the Rust ``parse_artboards`` (the cross-language SVG read contract).
    """
    from document.artboard import Artboard
    out = []
    for child in root:
        if _strip_ns(child.tag) != "namedview":
            continue
        for page in child:
            if _strip_ns(page.tag) != "page":
                continue
            label = (page.get(f"{{{_INKSCAPE_NS}}}label")
                     or page.get("inkscape:label") or "")
            page_id = page.get("id") or ""
            name = page_id if not label else label
            out.append(Artboard(
                id=page_id,
                name=name,
                x=_pt(_parse_float_attr(page, "x", 0.0)),
                y=_pt(_parse_float_attr(page, "y", 0.0)),
                width=_pt(_parse_float_attr(page, "width", 0.0)),
                height=_pt(_parse_float_attr(page, "height", 0.0)),
                fill=_jas_get(page, "fill") or "transparent",
                show_center_mark=_jas_get(page, "center-mark") == "true",
                show_cross_hairs=_jas_get(page, "cross-hairs") == "true",
                show_video_safe_areas=_jas_get(page, "video-safe-areas") == "true",
                video_ruler_pixel_aspect_ratio=_safe_float(_jas_get(page, "video-ruler-pixel-aspect-ratio"), 1.0),
            ))
    return tuple(out)


def _parse_artboard_options(root: ET.Element):
    """The two switches all the artboards share, both on until turned off."""
    from document.artboard import ArtboardOptions
    view = next((c for c in root if _strip_ns(c.tag) == "namedview"), None)
    on = {} if view is None else {name: _jas_get(view, name.replace("_", "-")) != "false"
                                  for name in ("fade_region_outside_artboard", "update_while_dragging")}
    return ArtboardOptions(**on)


_MAX_GROUP_DEPTH = 64
_FLATTEN_USE_CLONE_LIMIT = 100_000
_FLATTEN_INHERITED_ATTRS = (
    "fill", "fill-opacity", "fill-rule",
    "stroke", "stroke-width", "stroke-opacity", "stroke-linecap",
    "stroke-linejoin", "stroke-miterlimit", "stroke-dasharray", "stroke-dashoffset",
    "color",
    "font-family", "font-size", "font-weight", "font-style", "font-variant",
    "text-transform", "text-anchor", "text-decoration", "letter-spacing", "line-height",
    "dominant-baseline", "direction",
    "visibility",
)
_FLATTEN_NON_VISUAL_TAGS = frozenset({
    "defs", "style", "title", "desc", "metadata", "script", "namedview",
    "linearGradient", "radialGradient", "stop",
    "clipPath", "mask", "filter", "pattern", "marker",
})


def _flatten_parse_style_map(style: str) -> dict[str, str]:
    out: dict[str, str] = {}
    for item in _split_css_declarations(style):
        if ":" not in item:
            continue
        k, v = item.split(":", 1)
        k = _ascii_lower(_trim_svg_ws(k))
        v, _ = _strip_top_level_important(_trim_svg_ws(v))
        if k and v:
            out[k] = v
    return out


def _flatten_strip_style_prop(style: str, prop: str) -> str:
    kept: list[str] = []
    prop_low = _ascii_lower(prop)
    for item in _split_css_declarations(style):
        trimmed = _trim_svg_ws(item)
        if not trimmed:
            continue
        if ":" in trimmed:
            k, _ = trimmed.split(":", 1)
            if _ascii_lower(_trim_svg_ws(k)) == prop_low:
                continue
        kept.append(trimmed)
    return "; ".join(kept)


def _flatten_parse_opacity(raw: str) -> float | None:
    v = _parse_svg_number_or_pct(raw)
    if v is None:
        return None
    return max(0.0, min(1.0, v))


_FLATTEN_DRAWABLE_TAGS = frozenset({
    "rect", "circle", "ellipse", "line", "polyline", "polygon", "path",
    "g", "a", "switch", "svg", "use", "text",
})


def _flatten_is_deep_container(local: str, depth: int, in_text: bool) -> bool:
    return local == "g" or (not in_text and local == "a") or local == "switch" or (local == "svg" and depth > 0)


def _flatten_is_tier1_attrs(local: str, attrib: dict[str, str]) -> bool:
    if local in ("g", "switch"):
        return all(k == "transform" or k == "xmlns" or k.startswith("xmlns:") for k in attrib)
    if local == "a":
        return all(
            k in ("transform", "href", "xlink:href", "target", "xmlns")
            or k == f"{{{_XLINK_NS}}}href"
            or k.startswith("xmlns:")
            for k in attrib
        )
    return False


def _flatten_attr_or_style(attrib: dict[str, str], style_map: dict[str, str] | None, name: str) -> str | None:
    if style_map is not None and name in style_map:
        return style_map[name]
    return attrib.get(name)


def _flatten_non_none_prop(attrib: dict[str, str], style_map: dict[str, str] | None, name: str) -> str | None:
    raw = _flatten_attr_or_style(attrib, style_map, name)
    if raw is None:
        return None
    s = _trim_svg_ws(raw)
    if not s or _ascii_lower(s) == "none":
        return None
    return s


_ASPECT_RE = re.compile(r"[ \t\r\n\f]*(none|x(?:Min|Mid|Max)Y(?:Min|Mid|Max))[ \t\r\n\f]*(meet|slice)?[ \t\r\n\f]*")


def _aspect_words(said: str | None) -> tuple[str, bool]:
    """`(align, slices)`; a value outside SVG's preserveAspectRatio grammar falls back to `xMidYMid meet`."""
    m = _ASPECT_RE.fullmatch(said or "")
    return (m[1], m[2] == "slice") if m else ("xMidYMid", False)


_NON_VIEWPORT_PCT_ATTRS: frozenset[str] = frozenset({
    "fill", "stroke", "opacity", "fill-opacity", "stroke-opacity",
    "stop-color", "stop-opacity", "color", "flood-color", "flood-opacity",
    "lighting-color", "style",
})


def _asks_its_box(root: ET.Element) -> bool:
    """Whether something in a symbol is measured by the symbol's own box: a
    soft-clipped inner symbol, a viewport-dependent percentage, or a nested
    `<svg>` whose `width` or `height` is missing or not a length."""
    stack = list(root)
    while stack:
        n = stack.pop()
        if _SOFT_VP_CLIP_ATTR in n.attrib:
            return True
        if any("%" in v for k, v in n.attrib.items() if k not in _NON_VIEWPORT_PCT_ATTRS):
            return True
        if _strip_ns(n.tag) == "svg" and any(
            not any(
                (v := _flatten_svg_length_px(n.attrib.get(attr), 1.0, clamp_non_neg=True)) is not None and v >= 0.0
                for attr in (up, p)
            )
            for p, up in (("width", _USE_WIDTH_ATTR), ("height", _USE_HEIGHT_ATTR))
        ):
            return True
        stack.extend(n)
    return False


def _flatten_nested_svg_clips(attrib: dict[str, str], style_map: dict[str, str] | None) -> bool:
    """Whether a drawing in a drawing is cut at its edges: unless it says
    ``visible``, or ``auto``, which a browser draws whole too."""
    ov = _flatten_attr_or_style(attrib, style_map, "overflow")
    res = _flatten_overflow_clips(ov)
    return True if res is None else res


def _flatten_overflow_clips(raw: str | None) -> bool | None:
    """Parse one `overflow` value into `clips` (`True`/`False`), or `None` if
    absent, `"inherit"`, `"revert"`, or invalid (so `"revert"` falls back to
    each element's own UA default: clipping on nested `<svg>`/`<symbol>` and
    visible on root `<svg>`/`<g>`)."""
    if raw is None:
        return None
    low = _ascii_lower(_trim_svg_ws(raw))
    if not low or low in ("inherit", "revert"):
        return None
    if low in ("initial", "unset"):
        return False
    toks = _split_svg_ws(low)
    if 1 <= len(toks) <= 2 and all(w in ("visible", "hidden", "clip", "scroll", "auto") for w in toks):
        return toks[0] not in ("visible", "auto")
    return None


_CALC_DIM_NUM = (0, 0, 0)
_CALC_DIM_LEN = (1, 0, 0)
_CALC_DIM_ANG = (0, 1, 0)
_CALC_DIM_PCT = (0, 0, 1)
# Blink's saturated layout max (`kMaxLayoutUnit` = 2^25 - 4); exact in f32/f64 and pt (×0.75).
_CALC_MAX_FINITE = 33554428.0
_CALC_MAX_DEPTH = 99
_CALC_FN_NAMES = frozenset({
    "calc", "-webkit-calc", "min", "max", "clamp",
    "abs", "sign", "round", "mod", "rem",
    "sin", "cos", "tan", "asin", "acos", "atan", "atan2",
    "pow", "sqrt", "hypot", "log", "exp",
})
_CALC_ROUND_STRATEGIES = frozenset({"nearest", "up", "down", "to-zero"})


def _calc_is_ws(ch: str) -> bool:
    return ch in (" ", "\t", "\n", "\r", "\f")


def _calc_skip_ws_and_comments(buf: str, pos: int) -> tuple[int, bool]:
    """Skip CSS whitespace and `/* ... */` comments starting at `pos`.
    Returns `(new_pos, had_real_ws)` (comments alone are NOT whitespace)."""
    n = len(buf)
    had_ws = False
    while pos < n:
        if _calc_is_ws(buf[pos]):
            had_ws = True
            pos += 1
        elif pos + 1 < n and buf[pos] == "/" and buf[pos + 1] == "*":
            end = buf.find("*/", pos + 2)
            pos = n if end < 0 else end + 2
        else:
            break
    return pos, had_ws


def _calc_read_ident(buf: str, pos: int, allow_leading_minus: bool = True) -> tuple[str, int] | None:
    """Read a CSS identifier (with backslash escapes per CSS Syntax Level 3 §4.3.7)
    starting at `pos`. Returns `(ascii_lowercased_ident, end_pos)` or `None`."""
    n = len(buf)
    i = pos
    if i >= n:
        return None

    def is_hex(ch: str) -> bool:
        return ("0" <= ch <= "9") or ("a" <= ch <= "f") or ("A" <= ch <= "F")

    def is_ident_start_plain(ch: str) -> bool:
        o = ord(ch)
        return (65 <= o <= 90) or (97 <= o <= 122) or ch == "_" or o >= 0x80

    def is_ident_cont_plain(ch: str) -> bool:
        o = ord(ch)
        return (65 <= o <= 90) or (97 <= o <= 122) or (48 <= o <= 57) or ch in ("_", "-") or o >= 0x80

    def is_valid_escape_at(k: int) -> bool:
        return k < n and buf[k] == "\\" and (k + 1 >= n or buf[k + 1] not in ("\n", "\r", "\f"))

    out: list[str] = []
    if buf[i] == "-":
        if not allow_leading_minus or i + 1 >= n:
            return None
        nxt = buf[i + 1]
        if nxt == "-":
            out.append("--")
            i += 2
        elif is_ident_start_plain(nxt) or is_valid_escape_at(i + 1):
            out.append("-")
            i += 1
        else:
            return None
    elif not (is_ident_start_plain(buf[i]) or is_valid_escape_at(i)):
        return None

    while i < n:
        ch = buf[i]
        if is_ident_cont_plain(ch):
            out.append(ch)
            i += 1
        elif is_valid_escape_at(i):
            i += 1
            if i >= n:
                out.append("\ufffd")
                break
            if is_hex(buf[i]):
                hstart = i
                hend = min(n, i + 6)
                while i < hend and is_hex(buf[i]):
                    i += 1
                cp = int(buf[hstart:i], 16)
                if i < n:
                    if buf[i] == "\r" and i + 1 < n and buf[i + 1] == "\n":
                        i += 2
                    elif _calc_is_ws(buf[i]):
                        i += 1
                if cp == 0 or cp > 0x10FFFF or (0xD800 <= cp <= 0xDFFF):
                    out.append("\ufffd")
                else:
                    out.append(chr(cp))
            else:
                out.append(buf[i])
                i += 1
        else:
            break
    if not out:
        return None
    return _ascii_lower("".join(out)), i


def _match_calc_fn_prefix(buf: str, pos: int) -> tuple[str, int] | None:
    parsed = _calc_read_ident(buf, pos, allow_leading_minus=True)
    if parsed is None:
        return None
    name, end = parsed
    if end < len(buf) and buf[end] == "(" and name in _CALC_FN_NAMES:
        return name, end + 1
    return None


def _css_calc_pow(a: float, b: float) -> float:
    if math.isnan(a) or math.isnan(b):
        return math.nan
    if b == 0.0:
        return 1.0
    if a == 1.0:
        return 1.0
    if a == 0.0:
        neg_zero = math.copysign(1.0, a) < 0.0
        is_odd_int = math.isfinite(b) and b == math.trunc(b) and (int(b) & 1) == 1
        if b < 0.0:
            return -math.inf if (neg_zero and is_odd_int) else math.inf
        return -0.0 if (neg_zero and is_odd_int) else 0.0
    if a < 0.0 and math.isfinite(a) and math.isfinite(b) and b != math.trunc(b):
        return math.nan
    try:
        return math.pow(a, b)
    except ValueError:
        return math.nan
    except OverflowError:
        if a < 0.0 and math.isfinite(b) and b == math.trunc(b) and (int(b) & 1) == 1:
            return -math.inf
        return math.inf


def _css_calc_round(strategy: str, a: float, b: float) -> float:
    if math.isnan(a) or math.isnan(b):
        return math.nan
    step = abs(b)
    if step == 0.0:
        return math.nan
    if math.isinf(a) and math.isinf(step):
        return math.nan
    if math.isinf(a):
        return a
    if math.isinf(step):
        if strategy in ("nearest", "to-zero"):
            return math.copysign(0.0, a)
        if strategy == "up":
            if a > 0.0:
                return math.inf
            return a if a == 0.0 else -0.0
        # down
        if a < 0.0:
            return -math.inf
        return a if a == 0.0 else 0.0
    q = a / step
    if not math.isfinite(q):
        return a
    lo = math.floor(q) * step
    hi = math.ceil(q) * step
    if strategy == "up":
        res = hi
    elif strategy == "down":
        res = lo
    elif strategy == "to-zero":
        res = math.trunc(q) * step
    else:
        # nearest: ties toward +infinity (CSS Values 4 §10.4)
        if lo == hi:
            res = lo
        else:
            res = hi if (hi - a) <= (a - lo) else lo
    if res == 0.0:
        return math.copysign(0.0, a)
    return res


def _css_calc_mod(a: float, b: float) -> float:
    if math.isnan(a) or math.isnan(b) or math.isinf(a) or b == 0.0:
        return math.nan
    if math.isinf(b):
        if (a > 0.0 and b < 0.0) or (a < 0.0 and b > 0.0):
            return math.nan
        return a
    r = a - math.floor(a / b) * b
    if r == 0.0:
        return math.copysign(0.0, b)
    return r


def _css_calc_rem(a: float, b: float) -> float:
    if math.isnan(a) or math.isnan(b) or math.isinf(a) or b == 0.0:
        return math.nan
    if math.isinf(b):
        return a
    return math.fmod(a, b)


def _css_calc_trig(fn: str, val: float, is_angle: bool) -> float:
    if math.isnan(val) or math.isinf(val):
        return math.nan
    if is_angle:
        if val == 0.0:
            return 1.0 if fn == "cos" else val
        d = math.fmod(val, 360.0)
        if d < 0.0:
            d += 360.0
        if fn == "sin":
            if d == 0.0 or d == 180.0:
                return 0.0
            if d == 90.0:
                return 1.0
            if d == 270.0:
                return -1.0
            return math.sin(math.radians(d))
        if fn == "cos":
            if d == 0.0:
                return 1.0
            if d == 90.0 or d == 270.0:
                return 0.0
            if d == 180.0:
                return -1.0
            return math.cos(math.radians(d))
        # tan
        if d == 0.0 or d == 180.0:
            return 0.0
        if d == 90.0:
            return math.inf
        if d == 270.0:
            return -math.inf
        return math.tan(math.radians(d))
    if fn == "sin":
        return math.sin(val)
    if fn == "cos":
        return math.cos(val)
    return math.tan(val)


def _eval_css_calc_raw(
    raw: str,
    *,
    mode: str,
    whole: float = 0.0,
    font: float = 16.0,
    root_font: float = 16.0,
    root_vw: float = 300.0,
    root_vh: float = 150.0,
    allow_pct: bool = True,
    pct_as_number: bool = False,
    env: dict[str, float] | None = None,
) -> tuple[float, tuple[int, int, int]] | None:
    """Parse and evaluate a CSS Values 4 math expression, returning `(value, (len, ang, pct))`."""
    buf = _trim_svg_ws(raw)
    n = len(buf)
    start_pos, _ = _calc_skip_ws_and_comments(buf, 0)
    if _match_calc_fn_prefix(buf, start_pos) is None:
        return None
    pos = [start_pos]

    def skip_ws() -> bool:
        new_pos, had_ws = _calc_skip_ws_and_comments(buf, pos[0])
        pos[0] = new_pos
        return had_ws

    def is_canonical_dim(dim: tuple[int, int, int]) -> bool:
        return dim in (_CALC_DIM_NUM, _CALC_DIM_LEN, _CALC_DIM_ANG, _CALC_DIM_PCT)

    def resolve_unit(v: float, unit: str) -> tuple[float, tuple[int, int, int]] | None:
        if unit == "":
            return (v, _CALC_DIM_NUM)
        if unit == "%":
            if mode == "length":
                if not allow_pct or not math.isfinite(whole):
                    return None
                out = v * whole / 100.0
                return (out, _CALC_DIM_LEN) if math.isfinite(out) else None
            if mode == "number" and pct_as_number:
                out = v / 100.0
                return (out, _CALC_DIM_NUM) if math.isfinite(out) else None
            if mode == "color" and allow_pct:
                return (v, _CALC_DIM_PCT) if math.isfinite(v) else None
            return None
        u = _ascii_lower(unit)
        if u == "px":
            out, dim = v, _CALC_DIM_LEN
        elif u == "in":
            out, dim = v * 96.0, _CALC_DIM_LEN
        elif u == "cm":
            out, dim = v * (96.0 / 2.54), _CALC_DIM_LEN
        elif u == "mm":
            out, dim = v * (96.0 / 25.4), _CALC_DIM_LEN
        elif u == "q":
            out, dim = v * (96.0 / 101.6), _CALC_DIM_LEN
        elif u == "pt":
            out, dim = v * (96.0 / 72.0), _CALC_DIM_LEN
        elif u == "pc":
            out, dim = v * 16.0, _CALC_DIM_LEN
        elif u in ("em", "ic"):
            out, dim = v * font, _CALC_DIM_LEN
        elif u in ("rem", "ric"):
            out, dim = v * root_font, _CALC_DIM_LEN
        elif u in ("ex", "ch"):
            out, dim = v * (font * 0.5), _CALC_DIM_LEN
        elif u in ("rex", "rch"):
            out, dim = v * (root_font * 0.5), _CALC_DIM_LEN
        elif u == "cap":
            out, dim = v * (font * 0.7), _CALC_DIM_LEN
        elif u == "rcap":
            out, dim = v * (root_font * 0.7), _CALC_DIM_LEN
        elif u == "lh":
            out, dim = v * (font * 1.2), _CALC_DIM_LEN
        elif u == "rlh":
            out, dim = v * (root_font * 1.2), _CALC_DIM_LEN
        elif u in ("vw", "svw", "lvw", "dvw", "vi", "svi", "lvi", "dvi", "cqw", "cqi"):
            out, dim = v * root_vw / 100.0, _CALC_DIM_LEN
        elif u in ("vh", "svh", "lvh", "dvh", "vb", "svb", "lvb", "dvb", "cqh", "cqb"):
            out, dim = v * root_vh / 100.0, _CALC_DIM_LEN
        elif u in ("vmin", "svmin", "lvmin", "dvmin", "cqmin"):
            if not (math.isfinite(root_vw) and math.isfinite(root_vh)):
                return None
            out, dim = v * min(root_vw, root_vh) / 100.0, _CALC_DIM_LEN
        elif u in ("vmax", "svmax", "lvmax", "dvmax", "cqmax"):
            if not (math.isfinite(root_vw) and math.isfinite(root_vh)):
                return None
            out, dim = v * max(root_vw, root_vh) / 100.0, _CALC_DIM_LEN
        elif u == "deg":
            out, dim = v, _CALC_DIM_ANG
        elif u == "grad":
            out, dim = v * 0.9, _CALC_DIM_ANG
        elif u == "rad":
            out, dim = v * (180.0 / math.pi), _CALC_DIM_ANG
        elif u == "turn":
            out, dim = v * 360.0, _CALC_DIM_ANG
        else:
            return None
        return (out, dim) if math.isfinite(out) else None

    def close_paren_or_eof() -> bool:
        skip_ws()
        if pos[0] >= n:
            return True
        if buf[pos[0]] == ")":
            pos[0] += 1
            return True
        return False

    def try_consume_none(expect_comma: bool) -> bool:
        saved = pos[0]
        skip_ws()
        ident = _calc_read_ident(buf, pos[0], allow_leading_minus=False)
        if ident is not None and ident[0] == "none":
            after, _ = _calc_skip_ws_and_comments(buf, ident[1])
            if expect_comma:
                if after < n and buf[after] == ",":
                    pos[0] = after + 1
                    return True
            else:
                if after >= n:
                    pos[0] = after
                    return True
                if buf[after] == ")":
                    pos[0] = after + 1
                    return True
        pos[0] = saved
        return False

    def parse_math_fn(depth: int) -> tuple[float, tuple[int, int, int]] | None:
        # The caller has counted this function: its inside is no level more.
        if depth > _CALC_MAX_DEPTH:
            return None
        matched = _match_calc_fn_prefix(buf, pos[0])
        if matched is None:
            return None
        fn, after_lparen = matched
        pos[0] = after_lparen
        if fn in ("calc", "-webkit-calc"):
            res = parse_expr(depth)
            if res is None or not close_paren_or_eof():
                return None
            return res
        if fn in ("min", "max"):
            first = parse_expr(depth)
            if first is None or not is_canonical_dim(first[1]):
                return None
            val, dim = first
            is_min = fn == "min"
            while True:
                skip_ws()
                if pos[0] < n and buf[pos[0]] == ",":
                    pos[0] += 1
                    nxt = parse_expr(depth)
                    if nxt is None or nxt[1] != dim:
                        return None
                    if math.isnan(val) or math.isnan(nxt[0]):
                        val = math.nan
                    elif is_min:
                        val = val if val < nxt[0] else nxt[0]
                    else:
                        val = val if val > nxt[0] else nxt[0]
                else:
                    break
            if not close_paren_or_eof():
                return None
            return (val, dim)
        if fn == "clamp":
            # clamp(lo | none, mid, hi | none)
            lo_val: float | None = None
            lo_dim: tuple[int, int, int] | None = None
            if not try_consume_none(expect_comma=True):
                lo = parse_expr(depth)
                if lo is None:
                    return None
                lo_val, lo_dim = lo
                skip_ws()
                if pos[0] >= n or buf[pos[0]] != ",":
                    return None
                pos[0] += 1
            mid = parse_expr(depth)
            if mid is None or not is_canonical_dim(mid[1]):
                return None
            if lo_dim is not None and lo_dim != mid[1]:
                return None
            skip_ws()
            if pos[0] >= n or buf[pos[0]] != ",":
                return None
            pos[0] += 1
            hi_val: float | None = None
            if not try_consume_none(expect_comma=False):
                hi = parse_expr(depth)
                if hi is None or hi[1] != mid[1]:
                    return None
                if not close_paren_or_eof():
                    return None
                hi_val = hi[0]
            if (
                (lo_val is not None and math.isnan(lo_val))
                or math.isnan(mid[0])
                or (hi_val is not None and math.isnan(hi_val))
            ):
                return (math.nan, mid[1])
            val = mid[0]
            if hi_val is not None and hi_val < val:
                val = hi_val
            if lo_val is not None and lo_val > val:
                val = lo_val
            return (val, mid[1])
        if fn == "abs":
            arg = parse_expr(depth)
            if arg is None or not is_canonical_dim(arg[1]) or not close_paren_or_eof():
                return None
            return (math.fabs(arg[0]), arg[1])
        if fn == "sign":
            arg = parse_expr(depth)
            if arg is None or not is_canonical_dim(arg[1]) or not close_paren_or_eof():
                return None
            v = arg[0]
            if math.isnan(v):
                return (math.nan, _CALC_DIM_NUM)
            if v == 0.0:
                return (v, _CALC_DIM_NUM)
            return (1.0 if v > 0.0 else -1.0, _CALC_DIM_NUM)
        if fn == "round":
            strategy = "nearest"
            saved = pos[0]
            skip_ws()
            ident = _calc_read_ident(buf, pos[0], allow_leading_minus=False)
            if ident is not None and ident[0] in _CALC_ROUND_STRATEGIES:
                after, _ = _calc_skip_ws_and_comments(buf, ident[1])
                if after < n and buf[after] == ",":
                    strategy = ident[0]
                    pos[0] = after + 1
                else:
                    pos[0] = saved
            else:
                pos[0] = saved
            a = parse_expr(depth)
            if a is None or not is_canonical_dim(a[1]):
                return None
            skip_ws()
            if pos[0] < n and buf[pos[0]] == ",":
                pos[0] += 1
                b = parse_expr(depth)
                if b is None or b[1] != a[1]:
                    return None
                step = b[0]
            elif a[1] == _CALC_DIM_NUM:
                step = 1.0
            else:
                return None
            if not close_paren_or_eof():
                return None
            return (_css_calc_round(strategy, a[0], step), a[1])
        if fn in ("mod", "rem"):
            a = parse_expr(depth)
            if a is None or not is_canonical_dim(a[1]):
                return None
            skip_ws()
            if pos[0] >= n or buf[pos[0]] != ",":
                return None
            pos[0] += 1
            b = parse_expr(depth)
            if b is None or b[1] != a[1] or not close_paren_or_eof():
                return None
            out = _css_calc_mod(a[0], b[0]) if fn == "mod" else _css_calc_rem(a[0], b[0])
            return (out, a[1])
        if fn in ("sin", "cos", "tan"):
            a = parse_expr(depth)
            if a is None or a[1] not in (_CALC_DIM_NUM, _CALC_DIM_ANG) or not close_paren_or_eof():
                return None
            return (_css_calc_trig(fn, a[0], a[1] == _CALC_DIM_ANG), _CALC_DIM_NUM)
        if fn in ("asin", "acos", "atan"):
            a = parse_expr(depth)
            if a is None or a[1] != _CALC_DIM_NUM or not close_paren_or_eof():
                return None
            v = a[0]
            if math.isnan(v):
                return (math.nan, _CALC_DIM_ANG)
            if fn == "asin":
                out = math.degrees(math.asin(v)) if -1.0 <= v <= 1.0 else math.nan
            elif fn == "acos":
                out = math.degrees(math.acos(v)) if -1.0 <= v <= 1.0 else math.nan
            else:
                out = math.degrees(math.atan(v))
            return (out, _CALC_DIM_ANG)
        if fn == "atan2":
            y = parse_expr(depth)
            if y is None:
                return None
            skip_ws()
            if pos[0] >= n or buf[pos[0]] != ",":
                return None
            pos[0] += 1
            x = parse_expr(depth)
            if x is None or x[1] != y[1] or not close_paren_or_eof():
                return None
            if math.isnan(y[0]) or math.isnan(x[0]):
                return (math.nan, _CALC_DIM_ANG)
            return (math.degrees(math.atan2(y[0], x[0])), _CALC_DIM_ANG)
        if fn == "pow":
            a = parse_expr(depth)
            if a is None or a[1] != _CALC_DIM_NUM:
                return None
            skip_ws()
            if pos[0] >= n or buf[pos[0]] != ",":
                return None
            pos[0] += 1
            b = parse_expr(depth)
            if b is None or b[1] != _CALC_DIM_NUM or not close_paren_or_eof():
                return None
            return (_css_calc_pow(a[0], b[0]), _CALC_DIM_NUM)
        if fn == "sqrt":
            a = parse_expr(depth)
            if a is None or a[1] != _CALC_DIM_NUM or not close_paren_or_eof():
                return None
            v = a[0]
            if math.isnan(v) or v < 0.0:
                return (math.nan, _CALC_DIM_NUM)
            return (math.sqrt(v), _CALC_DIM_NUM)
        if fn == "hypot":
            first = parse_expr(depth)
            if first is None or not is_canonical_dim(first[1]):
                return None
            dim = first[1]
            vals = [first[0]]
            while True:
                skip_ws()
                if pos[0] < n and buf[pos[0]] == ",":
                    pos[0] += 1
                    nxt = parse_expr(depth)
                    if nxt is None or nxt[1] != dim:
                        return None
                    vals.append(nxt[0])
                else:
                    break
            if not close_paren_or_eof():
                return None
            if any(math.isnan(v) for v in vals):
                return (math.nan, dim)
            if any(math.isinf(v) for v in vals):
                return (math.inf, dim)
            if len(vals) == 1:
                return (math.fabs(vals[0]), dim)
            m = max(math.fabs(v) for v in vals)
            if m == 0.0:
                return (0.0, dim)
            return (m * math.sqrt(sum((v / m) ** 2 for v in vals)), dim)
        if fn == "log":
            a = parse_expr(depth)
            if a is None or a[1] != _CALC_DIM_NUM:
                return None
            skip_ws()
            base: float | None = None
            if pos[0] < n and buf[pos[0]] == ",":
                pos[0] += 1
                b = parse_expr(depth)
                if b is None or b[1] != _CALC_DIM_NUM:
                    return None
                base = b[0]
            if not close_paren_or_eof():
                return None
            v = a[0]
            if math.isnan(v) or v < 0.0:
                return (math.nan, _CALC_DIM_NUM)
            if base is None:
                if v == 0.0:
                    return (-math.inf, _CALC_DIM_NUM)
                if math.isinf(v):
                    return (math.inf, _CALC_DIM_NUM)
                return (math.log(v), _CALC_DIM_NUM)
            if math.isnan(base) or base <= 0.0 or base == 1.0 or math.isinf(base):
                return (math.nan, _CALC_DIM_NUM)
            lb = math.log(base)
            if v == 0.0:
                return (-math.inf if lb > 0.0 else math.inf, _CALC_DIM_NUM)
            if math.isinf(v):
                return (math.inf if lb > 0.0 else -math.inf, _CALC_DIM_NUM)
            return (math.log(v) / lb, _CALC_DIM_NUM)
        if fn == "exp":
            a = parse_expr(depth)
            if a is None or a[1] != _CALC_DIM_NUM or not close_paren_or_eof():
                return None
            v = a[0]
            if math.isnan(v):
                return (math.nan, _CALC_DIM_NUM)
            if v == -math.inf:
                return (0.0, _CALC_DIM_NUM)
            if v == math.inf:
                return (math.inf, _CALC_DIM_NUM)
            try:
                return (math.exp(v), _CALC_DIM_NUM)
            except OverflowError:
                return (math.inf, _CALC_DIM_NUM)
        return None

    def parse_factor(depth: int) -> tuple[float, tuple[int, int, int]] | None:
        if depth > _CALC_MAX_DEPTH:
            return None
        skip_ws()
        i = pos[0]
        if i >= n:
            return None
        if _match_calc_fn_prefix(buf, i) is not None:
            return parse_math_fn(depth + 1)
        if buf[i] == "(":
            pos[0] = i + 1
            res = parse_expr(depth + 1)
            if res is None or not close_paren_or_eof():
                return None
            return res
        # CSS Values 4 §10.9 `<calc-constant>`: e | pi | infinity | -infinity | NaN (plus relative-color env)
        ident = _calc_read_ident(buf, i, allow_leading_minus=True)
        if ident is not None:
            kw, j = ident
            if j < n and buf[j] == "(":
                return None
            pos[0] = j
            if env is not None and kw in env:
                return (env[kw], _CALC_DIM_NUM)
            if kw == "pi":
                return (math.pi, _CALC_DIM_NUM)
            if kw == "e":
                return (math.e, _CALC_DIM_NUM)
            if kw == "infinity":
                return (math.inf, _CALC_DIM_NUM)
            if kw == "-infinity":
                return (-math.inf, _CALC_DIM_NUM)
            if kw == "nan":
                return (math.nan, _CALC_DIM_NUM)
            return None
        num_start = i
        if i < n and buf[i] in "+-":
            i += 1
        int_start = i
        while i < n and "0" <= buf[i] <= "9":
            i += 1
        has_digits = i > int_start
        if i < n and buf[i] == ".":
            i += 1
            frac_start = i
            while i < n and "0" <= buf[i] <= "9":
                i += 1
            has_digits = has_digits or (i > frac_start)
        if not has_digits:
            return None
        if i < n and buf[i] in "eE":
            j = i + 1
            if j < n and buf[j] in "+-":
                j += 1
            exp_start = j
            while j < n and "0" <= buf[j] <= "9":
                j += 1
            if j > exp_start:
                i = j
        v = _parse_svg_number_strict(buf[num_start:i])
        if v is None:
            return None
        if i < n and buf[i] == "%":
            unit = "%"
            i += 1
        else:
            u_ident = _calc_read_ident(buf, i, allow_leading_minus=False)
            if u_ident is not None:
                unit, i = u_ident
            else:
                unit = ""
        pos[0] = i
        return resolve_unit(v, unit)

    def parse_term(depth: int) -> tuple[float, tuple[int, int, int]] | None:
        lhs = parse_factor(depth)
        if lhs is None:
            return None
        while True:
            saved = pos[0]
            skip_ws()
            if pos[0] < n and buf[pos[0]] in "*/":
                op = buf[pos[0]]
                pos[0] += 1
                rhs = parse_factor(depth)
                if rhs is None:
                    return None
                if op == "*":
                    dim = (lhs[1][0] + rhs[1][0], lhs[1][1] + rhs[1][1], lhs[1][2] + rhs[1][2])
                    if abs(dim[0]) > 1000 or abs(dim[1]) > 1000 or abs(dim[2]) > 1000:
                        return None
                    val = lhs[0] * rhs[0]
                else:
                    dim = (lhs[1][0] - rhs[1][0], lhs[1][1] - rhs[1][1], lhs[1][2] - rhs[1][2])
                    if abs(dim[0]) > 1000 or abs(dim[1]) > 1000 or abs(dim[2]) > 1000:
                        return None
                    if rhs[0] == 0.0:
                        if lhs[0] == 0.0 or math.isnan(lhs[0]):
                            val = math.nan
                        else:
                            val = math.copysign(math.inf, lhs[0]) * math.copysign(1.0, rhs[0])
                    else:
                        val = lhs[0] / rhs[0]
                lhs = (val, dim)
            else:
                pos[0] = saved
                break
        return lhs

    def parse_expr(depth: int) -> tuple[float, tuple[int, int, int]] | None:
        lhs = parse_term(depth)
        if lhs is None:
            return None
        while True:
            saved = pos[0]
            had_ws_before = skip_ws()
            if pos[0] < n and buf[pos[0]] in "+-":
                if not had_ws_before:
                    return None
                op = buf[pos[0]]
                pos[0] += 1
                if not skip_ws():
                    return None
                rhs = parse_term(depth)
                if rhs is None or lhs[1] != rhs[1]:
                    return None
                val = (lhs[0] + rhs[0]) if op == "+" else (lhs[0] - rhs[0])
                lhs = (val, lhs[1])
            else:
                pos[0] = saved
                break
        return lhs

    res = parse_math_fn(0)
    skip_ws()
    if res is None or pos[0] != n:
        return None
    return res


def _eval_css_calc(
    raw: str,
    *,
    mode: str,
    whole: float = 0.0,
    font: float = 16.0,
    root_font: float = 16.0,
    root_vw: float = 300.0,
    root_vh: float = 150.0,
    allow_unitless: bool = False,
    allow_pct: bool = True,
    pct_as_number: bool = False,
) -> float | None:
    """Evaluate a CSS Values 4 math expression (`calc()`, `-webkit-calc()`, `min()`, `max()`,
    `clamp()`, `abs()`, `sign()`, `round()`, `mod()`, `rem()`, `sin()`, `cos()`, `tan()`,
    `asin()`, `acos()`, `atan()`, `atan2()`, `pow()`, `sqrt()`, `hypot()`, `log()`, `exp()`).
    `mode` is `'length'`, `'angle'`, or `'number'`.
    Mirrors Rust `eval_css_calc` and Swift `evalCssCalc`."""
    res = _eval_css_calc_raw(
        raw,
        mode=mode,
        whole=whole,
        font=font,
        root_font=root_font,
        root_vw=root_vw,
        root_vh=root_vh,
        allow_pct=allow_pct,
        pct_as_number=pct_as_number,
    )
    if res is None:
        return None
    val, dim = res
    if mode == "length":
        if not (dim == _CALC_DIM_LEN or (dim == _CALC_DIM_NUM and allow_unitless)):
            return None
    elif mode == "angle":
        if dim != _CALC_DIM_ANG:
            return None
    elif mode == "number":
        if dim != _CALC_DIM_NUM:
            return None
    else:
        return None
    if math.isnan(val):
        return 0.0
    if mode == "angle":
        if math.isinf(val):
            return 0.0
        return val
    if mode == "length":
        if math.isinf(val):
            return _CALC_MAX_FINITE if val > 0.0 else -_CALC_MAX_FINITE
        if val > _CALC_MAX_FINITE:
            return _CALC_MAX_FINITE
        if val < -_CALC_MAX_FINITE:
            return -_CALC_MAX_FINITE
        return val
    if math.isinf(val):
        return _CALC_MAX_FINITE if val > 0.0 else -_CALC_MAX_FINITE
    return val


def _eval_css_calc_color(
    raw: str,
    *,
    pct_scale: float | None,
    allow_angle: bool = False,
    env: dict[str, float] | None = None,
) -> tuple[float, bool] | None:
    """Evaluate a CSS Values 4 math expression inside a CSS Color 4/5 channel, hue angle,
    or `color-mix()` percentage weight. Returns `(value, was_percent)`."""
    res = _eval_css_calc_raw(
        raw,
        mode="color",
        allow_pct=(pct_scale is not None),
        env=env,
    )
    if res is None:
        return None
    val, dim = res
    if allow_angle:
        if dim not in (_CALC_DIM_NUM, _CALC_DIM_ANG):
            return None
    else:
        if dim not in (_CALC_DIM_NUM, _CALC_DIM_PCT):
            return None
    is_pct = dim == _CALC_DIM_PCT
    if is_pct:
        assert pct_scale is not None
        val = val * (pct_scale / 100.0)
    if math.isnan(val):
        return (0.0, is_pct)
    if math.isinf(val):
        if allow_angle:
            return (0.0, is_pct)
        return (1e9 if val > 0.0 else -1e9, is_pct)
    return (val, is_pct)


def _is_css_calc(raw: str) -> bool:
    s = _trim_svg_ws(raw)
    pos, _ = _calc_skip_ws_and_comments(s, 0)
    return _match_calc_fn_prefix(s, pos) is not None


def _root_viewport_size(root_attrib: dict[str, str], root_font: float) -> tuple[float, float]:
    """Compute the document's CSS viewport `(vw*100, vh*100)` from the root `<svg>`:
    explicit non-% `width`/`height` take precedence over `viewBox`, falling back to
    `viewBox` dimensions, then `300x150` (matching Chrome 159)."""
    vb = _flatten_view_box(root_attrib)
    fb_w = vb[2] if vb is not None else 300.0
    fb_h = vb[3] if vb is not None else 150.0
    raw_w = root_attrib.get("width")
    raw_h = root_attrib.get("height")
    w = _flatten_svg_length_px(raw_w, math.nan, root_font, root_font, fb_w, fb_h) if raw_w is not None else None
    h = _flatten_svg_length_px(raw_h, math.nan, root_font, root_font, fb_w, fb_h) if raw_h is not None else None
    return (w if (w is not None and w > 0.0) else fb_w, h if (h is not None and h > 0.0) else fb_h)


def _flatten_svg_length_px(
    raw: str | None,
    whole: float,
    font: float = 16.0,
    root_font: float | None = None,
    root_vw: float = 300.0,
    root_vh: float = 150.0,
    *,
    clamp_non_neg: bool = False,
) -> float | None:
    if raw is None:
        return None
    s = _trim_svg_ws(raw)
    if not s:
        return None
    rf = font if root_font is None else root_font
    if _is_css_calc(s):
        out = _eval_css_calc(
            s,
            mode="length",
            whole=whole,
            font=font,
            root_font=rf,
            root_vw=root_vw,
            root_vh=root_vh,
            allow_unitless=True,
            allow_pct=math.isfinite(whole),
        )
        if out is None:
            return None
        return max(0.0, out) if clamp_non_neg else out
    m = re.fullmatch(r"([+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?)([ \t\n\x0c\r]*)([a-zA-Z%]*)", s)
    if not m:
        return None
    v = _parse_svg_number_strict(m.group(1))
    if v is None:
        return None
    sep = m.group(2)
    unit = _ascii_lower(m.group(3))
    if sep and unit:
        return None
    if unit == "%":
        out = v * whole / 100.0
        return out if math.isfinite(out) else None
    if unit in ("em", "ic"):
        out = v * font
        return out if math.isfinite(out) else None
    if unit in ("rem", "ric"):
        out = v * rf
        return out if math.isfinite(out) else None
    if unit in ("ex", "ch"):
        out = v * font * 0.5
        return out if math.isfinite(out) else None
    if unit in ("rex", "rch"):
        out = v * rf * 0.5
        return out if math.isfinite(out) else None
    if unit == "cap":
        out = v * font * 0.7
        return out if math.isfinite(out) else None
    if unit == "rcap":
        out = v * rf * 0.7
        return out if math.isfinite(out) else None
    if unit == "lh":
        out = v * font * 1.2
        return out if math.isfinite(out) else None
    if unit == "rlh":
        out = v * rf * 1.2
        return out if math.isfinite(out) else None
    if unit in ("vw", "svw", "lvw", "dvw", "vi", "svi", "lvi", "dvi", "cqw", "cqi"):
        out = v * root_vw / 100.0
        return out if math.isfinite(out) else None
    if unit in ("vh", "svh", "lvh", "dvh", "vb", "svb", "lvb", "dvb", "cqh", "cqb"):
        out = v * root_vh / 100.0
        return out if math.isfinite(out) else None
    if unit in ("vmin", "svmin", "lvmin", "dvmin", "cqmin"):
        if not (math.isfinite(root_vw) and math.isfinite(root_vh)):
            return None
        out = v * min(root_vw, root_vh) / 100.0
        return out if math.isfinite(out) else None
    if unit in ("vmax", "svmax", "lvmax", "dvmax", "cqmax"):
        if not (math.isfinite(root_vw) and math.isfinite(root_vh)):
            return None
        out = v * max(root_vw, root_vh) / 100.0
        return out if math.isfinite(out) else None
    per = {
        "": 1.0,
        "px": 1.0,
        "in": 96.0,
        "cm": 96.0 / 2.54,
        "mm": 96.0 / 25.4,
        "q": 96.0 / 101.6,
        "pt": 96.0 / 72.0,
        "pc": 16.0,
    }.get(unit)
    if per is None:
        return None
    out = v * per
    return out if math.isfinite(out) else None


def _flatten_view_box(attrib: dict[str, str]) -> tuple[float, float, float, float] | None:
    return _parse_view_box(attrib.get("viewBox"))


def _flatten_inner_svg_viewport(
    attrib: dict[str, str],
    parent_w: float,
    parent_h: float,
    font: float = 16.0,
    root_font: float = 16.0,
    root_vw: float = 300.0,
    root_vh: float = 150.0,
) -> tuple[str | None, float, float, tuple[float, float, float, float] | None]:
    def side(prop: str, whole: float, default: float, use_prop: str | None = None) -> float:
        clamp = prop in ("width", "height")
        for attr in ((use_prop, prop) if use_prop is not None else (prop,)):
            val = _flatten_svg_length_px(
                attrib.get(attr), whole, font, root_font, root_vw, root_vh, clamp_non_neg=clamp
            )
            if val is not None and (not clamp or val >= 0.0):
                return val
        return default

    x = side("x", parent_w, 0.0)
    y = side("y", parent_h, 0.0)
    w = side("width", parent_w, parent_w, _USE_WIDTH_ATTR)
    h = side("height", parent_h, parent_h, _USE_HEIGHT_ATTR)
    sx, sy, tx, ty = 1.0, 1.0, x, y
    cw, ch = w, h
    vb = _flatten_view_box(attrib)
    if vb is not None:
        bx, by, bw, bh = vb
        sx, sy = w / bw, h / bh
        fit, slices = _aspect_words(attrib.get("preserveAspectRatio"))
        if fit != "none":
            s = max(sx, sy) if slices else min(sx, sy)
            sx, sy = s, s

        def share(lo: str, hi: str) -> float:
            if lo in fit:
                return 0.0
            if hi in fit:
                return 1.0
            return 0.5

        tx = x - bx * sx + (w - bw * sx) * share("xMin", "xMax")
        ty = y - by * sy + (h - bh * sy) * share("YMin", "YMax")
        cw, ch = bw, bh
    tf = (
        f"matrix({sx!r},0,0,{sy!r},{tx!r},{ty!r})"
        if (sx, sy, tx, ty) != (1.0, 1.0, 0.0, 0.0)
        else None
    )
    clip = (
        ((x - tx) / sx, (y - ty) / sy, w / sx, h / sy)
        if (w > 0.0 and h > 0.0 and sx > 0.0 and sy > 0.0)
        else None
    )
    return (tf, cw, ch, clip)


def _system_language_ok(node: ET.Element) -> bool:
    """SVG `systemLanguage` conditional processing attribute (matches English locale `en` / `en-*`)."""
    raw = node.attrib.get("systemLanguage")
    if raw is None:
        return True
    for part in raw.split(","):
        tag = _ascii_lower(_trim_svg_ws(part))
        if tag == "en" or tag.startswith("en-"):
            return True
    return False


# What a browser asks of an element before it draws it: a language it reads and an
# extension it knows. Asked of what is drawn alone: a clip, a mask, a gradient, a
# marker, a pattern and `<defs>` work whatever they say.
_CONDITIONAL_TAGS: frozenset[str] = frozenset({
    "rect", "circle", "ellipse", "line", "polyline", "polygon", "path", "image",
    "g", "a", "switch", "svg", "symbol", "use", "foreignObject",
    "text", "tspan", "textPath",
})
_KNOWN_EXTENSIONS: frozenset[str] = frozenset({
    _XHTML_NS, "http://www.w3.org/1998/Math/MathML",
})


def _conditions_met(node: ET.Element) -> bool:
    if _strip_ns(node.tag) not in _CONDITIONAL_TAGS:
        return True
    raw = node.attrib.get("requiredExtensions")
    if raw is not None:
        names = _split_svg_ws(raw)
        if not names or any(n not in _KNOWN_EXTENSIONS for n in names):
            return False
    return _system_language_ok(node)


def _element_ns_uri(tag: str) -> str:
    """Extract the Clark-notation namespace URI from an ElementTree tag, or `""`."""
    if tag.startswith("{"):
        end = tag.find("}")
        if end > 0:
            return tag[1:end]
    return ""


def _flatten_first_drawn(children: list[ET.Element]) -> ET.Element | None:
    """The child a `<switch>` draws: the first this app can read. What asks for a language
    or an extension that is not here has been set aside (`_set_aside_undrawn`)."""
    return next((c for c in children if _strip_ns(c.tag) in _FLATTEN_DRAWABLE_TAGS), None)


# SVG 1.1 presentation attributes (§M.2), plus the CSS text properties this
# codec reads as attributes on text and `mix-blend-mode`. Mirrors Rust
# `PRESENTATION_PROPERTIES` and Swift `presentationProperties` (Row 619).
_CSS_PRESENTATION_PROPERTIES: frozenset[str] = frozenset({
    "alignment-baseline", "baseline-shift", "clip", "clip-path", "clip-rule",
    "color", "color-interpolation", "color-interpolation-filters",
    "color-profile", "color-rendering", "cursor", "direction", "display",
    "dominant-baseline", "enable-background", "fill", "fill-opacity",
    "fill-rule", "filter", "flood-color", "flood-opacity",
    "font-family", "font-size", "font-size-adjust", "font-stretch",
    "font-style", "font-variant", "font-variant-caps", "font-weight",
    "glyph-orientation-horizontal", "glyph-orientation-vertical",
    "image-rendering", "kerning", "letter-spacing", "lighting-color",
    "marker", "marker-end", "marker-mid", "marker-start", "mask", "mask-image", "mask-mode", "mask-type", "opacity",
    "overflow", "overflow-x", "overflow-inline", "paint-order", "pointer-events", "shape-rendering", "stop-color",
    "stop-opacity", "stroke", "stroke-dasharray", "stroke-dashoffset",
    "stroke-linecap", "stroke-linejoin", "stroke-miterlimit",
    "stroke-opacity", "stroke-width", "text-anchor", "text-decoration",
    "text-decoration-line", "text-decoration-style", "text-decoration-thickness",
    "text-rendering", "unicode-bidi", "visibility", "white-space", "white-space-collapse", "word-spacing",
    "writing-mode",
    "line-height", "text-align", "text-align-last", "text-indent",
    "text-transform",
    "mix-blend-mode",
    "isolation",
    "transform", "transform-origin", "transform-box",
    "translate", "rotate", "scale",
})

_CSS_WIDE_KEYWORDS: frozenset[str] = frozenset({"inherit", "initial", "unset", "revert"})
_CSS_TRANSFORM_ATTR = "_css_transform"
_CSS_TRANSFORM_ORIGIN_ATTR = "_css_transform_origin"
_CSS_TRANSFORM_BOX_ATTR = "_css_transform_box"
_CSS_TRANSLATE_ATTR = "_css_translate"
_CSS_ROTATE_ATTR = "_css_rotate"
_CSS_SCALE_ATTR = "_css_scale"
_CSS_TRANSFORM_PENDING_ATTRS = (
    _CSS_TRANSFORM_ATTR,
    _CSS_TRANSFORM_ORIGIN_ATTR,
    _CSS_TRANSFORM_BOX_ATTR,
    _CSS_TRANSLATE_ATTR,
    _CSS_ROTATE_ATTR,
    _CSS_SCALE_ATTR,
    "transform-origin",
)
_TEXTPATH_TRANSFORM_ATTR = "_jas_path_tf"
_TEXTPATH_PATH_LENGTH_ATTR = "_jas_path_len"
_TEXTPATH_EXTRA_OFFSET_ATTR = "_jas_tp_offset_px"


def _reverse_path_commands(cmds: tuple[PathCommand, ...]) -> tuple[PathCommand, ...]:
    """Reverse plain-segment path geometry for SVG 2 `<textPath side="right">`:
    reverse every subpath's segments and emit subpaths in reverse order so text
    flows from the end to the start (`_parse_path_d` expands S/T/A via
    `plain_segments`)."""
    subpaths: list[tuple[tuple[float, float], tuple[float, float], list[tuple[tuple[float, float], PathCommand]], bool]] = []
    cur_x = cur_y = start_x = start_y = 0.0
    has_subpath = False
    cur_segs: list[tuple[tuple[float, float], PathCommand]] = []

    def flush(closed: bool) -> None:
        nonlocal has_subpath, cur_segs
        if has_subpath:
            subpaths.append(((start_x, start_y), (cur_x, cur_y), cur_segs, closed))
            cur_segs = []
            has_subpath = False

    for cmd in cmds:
        match cmd:
            case MoveTo(x, y):
                flush(False)
                cur_x = start_x = x
                cur_y = start_y = y
                has_subpath = True
            case LineTo(x, y) | CurveTo(_, _, _, _, x, y) | QuadTo(_, _, x, y):
                if not has_subpath:
                    start_x, start_y, has_subpath = cur_x, cur_y, True
                cur_segs.append(((cur_x, cur_y), cmd))
                cur_x, cur_y = x, y
            case ClosePath():
                if has_subpath:
                    if abs(cur_x - start_x) > 1e-9 or abs(cur_y - start_y) > 1e-9:
                        cur_segs.append(((cur_x, cur_y), LineTo(start_x, start_y)))
                    cur_x, cur_y = start_x, start_y
                    flush(True)
    flush(False)

    non_empty = [sp for sp in subpaths if sp[2]]
    if non_empty:
        subpaths = non_empty

    out: list[PathCommand] = []
    for (sx, sy), (ex, ey), segs, closed in reversed(subpaths):
        out.append(MoveTo(sx, sy) if closed else MoveTo(ex, ey))
        for (p0x, p0y), seg in reversed(segs):
            match seg:
                case LineTo():
                    out.append(LineTo(p0x, p0y))
                case CurveTo(x1, y1, x2, y2, _, _):
                    out.append(CurveTo(x2, y2, x1, y1, p0x, p0y))
                case QuadTo(x1, y1, _, _):
                    out.append(QuadTo(x1, y1, p0x, p0y))
        if closed:
            out.append(ClosePath())
    return tuple(out)
# Where a path can stand and still be laid out, which is when its own transform counts
# for a text along it. Not in a `<title>`, a `<foreignObject>` or what no browser knows.
_TEXTPATH_PATH_STANDS_IN = frozenset({
    "path", "g", "a", "switch", "svg", "defs", "symbol", "clipPath", "mask", "pattern", "marker",
})


def _split_css_number_and_unit(raw: str) -> tuple[float, str] | None:
    """Split a CSS `<number><unit>` token with NO whitespace between number and unit."""
    s = _trim_svg_ws(raw)
    if not s:
        return None
    n = len(s)
    i = 1 if s[0] in "+-" else 0
    int_start = i
    while i < n and "0" <= s[i] <= "9":
        i += 1
    has_digits = i > int_start
    if i < n and s[i] == ".":
        i += 1
        frac_start = i
        while i < n and "0" <= s[i] <= "9":
            i += 1
        has_digits = has_digits or (i > frac_start)
    if not has_digits:
        return None
    if i < n and s[i] in "eE":
        j = i + 1
        if j < n and s[j] in "+-":
            j += 1
        exp_start = j
        while j < n and "0" <= s[j] <= "9":
            j += 1
        if j > exp_start:
            i = j
    v = _parse_svg_number_strict(s[:i])
    if v is None:
        return None
    unit = s[i:]
    if not unit.isascii():
        return None
    return (v, unit)


def _parse_css_length_or_pct(
    raw: str,
    whole: float,
    font: float,
    allow_unitless: bool,
    root_font: float = 16.0,
    root_vw: float = 300.0,
    root_vh: float = 150.0,
) -> float | None:
    if _is_css_calc(raw):
        return _eval_css_calc(
            raw,
            mode="length",
            whole=whole,
            font=font,
            root_font=root_font,
            root_vw=root_vw,
            root_vh=root_vh,
            allow_unitless=allow_unitless,
            allow_pct=True,
        )
    parsed = _split_css_number_and_unit(raw)
    if parsed is None:
        return None
    v, unit = parsed
    if unit == "":
        if allow_unitless or v == 0.0:
            return v
        return None
    if unit == "%":
        out = v * whole / 100.0
        return out if math.isfinite(out) else None
    u = _ascii_lower(unit)
    if u == "px":
        out = v
    elif u == "in":
        out = v * 96.0
    elif u == "cm":
        out = v * (96.0 / 2.54)
    elif u == "mm":
        out = v * (96.0 / 25.4)
    elif u == "q":
        out = v * (96.0 / 101.6)
    elif u == "pt":
        out = v * (96.0 / 72.0)
    elif u == "pc":
        out = v * 16.0
    elif u in ("em", "ic"):
        out = v * font
    elif u in ("rem", "ric"):
        out = v * root_font
    elif u in ("ex", "ch"):
        out = v * (font * 0.5)
    elif u in ("rex", "rch"):
        out = v * (root_font * 0.5)
    elif u == "cap":
        out = v * (font * 0.7)
    elif u == "rcap":
        out = v * (root_font * 0.7)
    elif u == "lh":
        out = v * (font * 1.2)
    elif u == "rlh":
        out = v * (root_font * 1.2)
    elif u in ("vw", "svw", "lvw", "dvw", "vi", "svi", "lvi", "dvi", "cqw", "cqi"):
        out = v * root_vw / 100.0
    elif u in ("vh", "svh", "lvh", "dvh", "vb", "svb", "lvb", "dvb", "cqh", "cqb"):
        out = v * root_vh / 100.0
    elif u in ("vmin", "svmin", "lvmin", "dvmin", "cqmin"):
        if not (math.isfinite(root_vw) and math.isfinite(root_vh)):
            return None
        out = v * min(root_vw, root_vh) / 100.0
    elif u in ("vmax", "svmax", "lvmax", "dvmax", "cqmax"):
        if not (math.isfinite(root_vw) and math.isfinite(root_vh)):
            return None
        out = v * max(root_vw, root_vh) / 100.0
    else:
        return None
    return out if math.isfinite(out) else None


def _parse_css_length_only(
    raw: str,
    font: float,
    allow_unitless: bool,
    root_font: float = 16.0,
    root_vw: float = 300.0,
    root_vh: float = 150.0,
) -> float | None:
    if _is_css_calc(raw):
        return _eval_css_calc(
            raw,
            mode="length",
            whole=0.0,
            font=font,
            root_font=root_font,
            root_vw=root_vw,
            root_vh=root_vh,
            allow_unitless=allow_unitless,
            allow_pct=False,
        )
    parsed = _split_css_number_and_unit(raw)
    if parsed is None or parsed[1] == "%":
        return None
    return _parse_css_length_or_pct(raw, 0.0, font, allow_unitless, root_font, root_vw, root_vh)


def _parse_css_angle_deg(raw: str) -> float | None:
    if _is_css_calc(raw):
        return _eval_css_calc(raw, mode="angle")
    parsed = _split_css_number_and_unit(raw)
    if parsed is None:
        return None
    v, unit = parsed
    if unit == "":
        return 0.0 if v == 0.0 else None
    u = _ascii_lower(unit)
    if u == "deg":
        out = v
    elif u == "grad":
        out = v * 0.9
    elif u == "rad":
        out = v * (180.0 / math.pi)
    elif u == "turn":
        out = v * 360.0
    else:
        return None
    return out if math.isfinite(out) else None


def _parse_css_scale_arg(raw: str) -> float | None:
    if _is_css_calc(raw):
        return _eval_css_calc(raw, mode="number", pct_as_number=True)
    parsed = _split_css_number_and_unit(raw)
    if parsed is None:
        return None
    v, unit = parsed
    if unit == "":
        return v
    if unit == "%":
        out = v / 100.0
        return out if math.isfinite(out) else None
    return None


def _parse_css_number_arg(raw: str) -> float | None:
    if _is_css_calc(raw):
        return _eval_css_calc(raw, mode="number", pct_as_number=False)
    return _parse_svg_number_strict(raw)


def _split_top_level_commas(s: str) -> list[str]:
    parts: list[str] = []
    start = 0
    depth = 0
    for i, ch in enumerate(s):
        if ch == "(":
            depth += 1
        elif ch == ")":
            if depth > 0:
                depth -= 1
        elif ch == "," and depth == 0:
            parts.append(_trim_svg_ws(s[start:i]))
            start = i + 1
    parts.append(_trim_svg_ws(s[start:]))
    return parts


def _split_top_level_ws(s: str) -> list[str] | None:
    tokens: list[str] = []
    n = len(s)
    i = 0
    while i < n:
        while i < n and s[i] in (" ", "\t", "\n", "\r", "\f"):
            i += 1
        if i >= n:
            break
        start = i
        depth = 0
        while i < n and (depth > 0 or s[i] not in (" ", "\t", "\n", "\r", "\f")):
            if s[i] == "(":
                depth += 1
            elif s[i] == ")":
                if depth == 0:
                    return None
                depth -= 1
            i += 1
        tokens.append(s[start:i])
    return tokens


def _m4_mul(a: list[float], b: list[float]) -> list[float]:
    """Column-major 4x4 matrix product (CSS Transforms 2 / matrix3d layout)."""
    out = [0.0] * 16
    for col in range(4):
        c4 = col * 4
        b0, b1, b2, b3 = b[c4], b[c4 + 1], b[c4 + 2], b[c4 + 3]
        for row in range(4):
            out[c4 + row] = (
                a[row] * b0
                + a[4 + row] * b1
                + a[8 + row] * b2
                + a[12 + row] * b3
            )
    return out


def _m4_rotate3d(rx_v: float, ry_v: float, rz_v: float, deg: float) -> list[float]:
    """Column-major 4x4 Rodrigues rotation; overflow-safe for large axis coordinates."""
    scale = max(abs(rx_v), abs(ry_v), abs(rz_v))
    if scale == 0.0 or not math.isfinite(scale):
        return [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
    nx, ny, nz = rx_v / scale, ry_v / scale, rz_v / scale
    norm = math.sqrt(nx * nx + ny * ny + nz * nz)
    ux, uy, uz = nx / norm, ny / norm, nz / norm
    rad = math.radians(deg)
    c_v, s_v = math.cos(rad), math.sin(rad)
    t = 1.0 - c_v
    return [
        t * ux * ux + c_v,
        t * ux * uy + uz * s_v,
        t * ux * uz - uy * s_v,
        0.0,
        t * ux * uy - uz * s_v,
        t * uy * uy + c_v,
        t * uy * uz + ux * s_v,
        0.0,
        t * ux * uz + uy * s_v,
        t * uy * uz - ux * s_v,
        t * uz * uz + c_v,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ]


def _parse_css_transform_list(
    val: str,
    ref_w: float,
    ref_h: float,
    font: float,
    root_font: float = 16.0,
    root_vw: float = 300.0,
    root_vh: float = 150.0,
) -> tuple[bool, Transform | None]:
    """Parse a CSS `transform` value in user units, composing a single 4x4 matrix
    and flattening to 2D once at the end (CSS Transforms 2).
    Returns `(True, Transform)` on valid function list, `(True, None)` on
    `none`/`initial`/`unset`/`revert`/`inherit`, and `(False, None)` on invalid syntax."""
    rest = _trim_svg_ws(val)
    if not rest:
        return (False, None)
    low = _ascii_lower(rest) if rest.isascii() else ""
    if low in ("none", "initial", "unset", "revert", "inherit"):
        return (True, None)
    acc: list[float] | None = None
    while rest:
        open_i = rest.find("(")
        if open_i <= 0:
            return (False, None)
        name_raw = rest[:open_i]
        if not name_raw.isascii() or not name_raw[0].isalpha() or not name_raw.isalnum():
            return (False, None)
        depth = 1
        close_i = -1
        for k in range(open_i + 1, len(rest)):
            ch = rest[k]
            if ch == "(":
                depth += 1
            elif ch == ")":
                depth -= 1
                if depth == 0:
                    close_i = k
                    break
        if close_i < 0:
            # CSS Syntax 3 §5.4.8: EOF closes unclosed functions at the end.
            inner = rest[open_i + 1:] + (")" * (depth - 1))
            next_rest = ""
        else:
            inner = rest[open_i + 1:close_i]
            next_rest = _trim_svg_ws(rest[close_i + 1:])
        parts = _split_top_level_commas(inner)
        if not parts or any(not p for p in parts):
            return (False, None)
        name = _ascii_lower(name_raw)
        if name == "matrix" and len(parts) == 6:
            nums = [_parse_css_number_arg(p) for p in parts]
            if any(x is None for x in nums):
                return (False, None)
            m = [
                nums[0], nums[1], 0.0, 0.0,
                nums[2], nums[3], 0.0, 0.0,
                0.0, 0.0, 1.0, 0.0,
                nums[4], nums[5], 0.0, 1.0,
            ]
        elif name == "matrix3d" and len(parts) == 16:
            nums = [_parse_css_number_arg(p) for p in parts]
            if any(x is None for x in nums):
                return (False, None)
            m = list(nums)
        elif name == "translate" and len(parts) in (1, 2):
            tx = _parse_css_length_or_pct(parts[0], ref_w, font, False, root_font, root_vw, root_vh)
            ty = _parse_css_length_or_pct(parts[1], ref_h, font, False, root_font, root_vw, root_vh) if len(parts) == 2 else 0.0
            if tx is None or ty is None:
                return (False, None)
            m = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, tx, ty, 0.0, 1.0]
        elif name == "translate3d" and len(parts) == 3:
            tx = _parse_css_length_or_pct(parts[0], ref_w, font, False, root_font, root_vw, root_vh)
            ty = _parse_css_length_or_pct(parts[1], ref_h, font, False, root_font, root_vw, root_vh)
            tz = _parse_css_length_only(parts[2], font, False, root_font, root_vw, root_vh)
            if tx is None or ty is None or tz is None:
                return (False, None)
            m = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, tx, ty, tz, 1.0]
        elif name == "translatex" and len(parts) == 1:
            tx = _parse_css_length_or_pct(parts[0], ref_w, font, False, root_font, root_vw, root_vh)
            if tx is None:
                return (False, None)
            m = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, tx, 0.0, 0.0, 1.0]
        elif name == "translatey" and len(parts) == 1:
            ty = _parse_css_length_or_pct(parts[0], ref_h, font, False, root_font, root_vw, root_vh)
            if ty is None:
                return (False, None)
            m = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, ty, 0.0, 1.0]
        elif name == "translatez" and len(parts) == 1:
            tz = _parse_css_length_only(parts[0], font, False, root_font, root_vw, root_vh)
            if tz is None:
                return (False, None)
            m = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, tz, 1.0]
        elif name == "scale" and len(parts) in (1, 2):
            sx = _parse_css_scale_arg(parts[0])
            sy = _parse_css_scale_arg(parts[1]) if len(parts) == 2 else sx
            if sx is None or sy is None:
                return (False, None)
            m = [sx, 0.0, 0.0, 0.0, 0.0, sy, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
        elif name == "scale3d" and len(parts) == 3:
            sx = _parse_css_scale_arg(parts[0])
            sy = _parse_css_scale_arg(parts[1])
            sz = _parse_css_scale_arg(parts[2])
            if sx is None or sy is None or sz is None:
                return (False, None)
            m = [sx, 0.0, 0.0, 0.0, 0.0, sy, 0.0, 0.0, 0.0, 0.0, sz, 0.0, 0.0, 0.0, 0.0, 1.0]
        elif name == "scalex" and len(parts) == 1:
            sx = _parse_css_scale_arg(parts[0])
            if sx is None:
                return (False, None)
            m = [sx, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
        elif name == "scaley" and len(parts) == 1:
            sy = _parse_css_scale_arg(parts[0])
            if sy is None:
                return (False, None)
            m = [1.0, 0.0, 0.0, 0.0, 0.0, sy, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
        elif name == "scalez" and len(parts) == 1:
            sz = _parse_css_scale_arg(parts[0])
            if sz is None:
                return (False, None)
            m = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, sz, 0.0, 0.0, 0.0, 0.0, 1.0]
        elif name in ("rotate", "rotatez") and len(parts) == 1:
            deg = _parse_css_angle_deg(parts[0])
            if deg is None:
                return (False, None)
            rad = math.radians(deg)
            c_v, s_v = math.cos(rad), math.sin(rad)
            m = [c_v, s_v, 0.0, 0.0, -s_v, c_v, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
        elif name == "rotatex" and len(parts) == 1:
            deg = _parse_css_angle_deg(parts[0])
            if deg is None:
                return (False, None)
            m = _m4_rotate3d(1.0, 0.0, 0.0, deg)
        elif name == "rotatey" and len(parts) == 1:
            deg = _parse_css_angle_deg(parts[0])
            if deg is None:
                return (False, None)
            m = _m4_rotate3d(0.0, 1.0, 0.0, deg)
        elif name == "rotate3d" and len(parts) == 4:
            rx_v = _parse_css_number_arg(parts[0])
            ry_v = _parse_css_number_arg(parts[1])
            rz_v = _parse_css_number_arg(parts[2])
            deg = _parse_css_angle_deg(parts[3])
            if rx_v is None or ry_v is None or rz_v is None or deg is None:
                return (False, None)
            m = _m4_rotate3d(rx_v, ry_v, rz_v, deg)
        elif name == "skew" and len(parts) in (1, 2):
            ax = _parse_css_angle_deg(parts[0])
            ay = _parse_css_angle_deg(parts[1]) if len(parts) == 2 else 0.0
            if ax is None or ay is None:
                return (False, None)
            kx = math.tan(math.radians(ax))
            ky = math.tan(math.radians(ay))
            if not (math.isfinite(kx) and math.isfinite(ky)):
                return (False, None)
            m = [1.0, ky, 0.0, 0.0, kx, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
        elif name == "skewx" and len(parts) == 1:
            ax = _parse_css_angle_deg(parts[0])
            if ax is None:
                return (False, None)
            kx = math.tan(math.radians(ax))
            if not math.isfinite(kx):
                return (False, None)
            m = [1.0, 0.0, 0.0, 0.0, kx, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
        elif name == "skewy" and len(parts) == 1:
            ay = _parse_css_angle_deg(parts[0])
            if ay is None:
                return (False, None)
            ky = math.tan(math.radians(ay))
            if not math.isfinite(ky):
                return (False, None)
            m = [1.0, ky, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
        else:
            return (False, None)
        if not all(math.isfinite(x) for x in m):
            return (False, None)
        acc = m if acc is None else _m4_mul(acc, m)
        if not all(math.isfinite(x) for x in acc):
            return (False, None)
        rest = next_rest
    if acc is None:
        return (True, None)
    f = Transform(a=acc[0], b=acc[1], c=acc[4], d=acc[5], e=acc[12], f=acc[13])
    if not all(math.isfinite(x) for x in (f.a, f.b, f.c, f.d, f.e, f.f)):
        return (False, None)
    return (True, f)


def _parse_css_transform_origin(
    val: str,
    ref_x: float,
    ref_y: float,
    ref_w: float,
    ref_h: float,
    font: float,
    allow_unitless: bool,
    root_font: float = 16.0,
    root_vw: float = 300.0,
    root_vh: float = 150.0,
) -> tuple[float, float] | None:
    s = _trim_svg_ws(val)
    if not s:
        return None
    tokens = _split_top_level_ws(s)
    if not tokens or len(tokens) > 3:
        return None
    if len(tokens) == 1 and tokens[0].isascii():
        low0 = _ascii_lower(tokens[0])
        if low0 in ("initial", "unset"):
            return (ref_x + 0.5 * ref_w, ref_y + 0.5 * ref_h)
        if low0 == "revert":
            return (ref_x, ref_y)

    def kind_of(tok: str) -> str:
        low = _ascii_lower(tok) if tok.isascii() else ""
        if low in ("left", "right"):
            return "h"
        if low in ("top", "bottom"):
            return "v"
        if low == "center":
            return "c"
        return "l"

    def eval_x(tok: str) -> float | None:
        low = _ascii_lower(tok) if tok.isascii() else ""
        if low == "left":
            return 0.0
        if low == "center":
            return 0.5 * ref_w
        if low == "right":
            return ref_w
        return _parse_css_length_or_pct(tok, ref_w, font, allow_unitless, root_font, root_vw, root_vh)

    def eval_y(tok: str) -> float | None:
        low = _ascii_lower(tok) if tok.isascii() else ""
        if low == "top":
            return 0.0
        if low == "center":
            return 0.5 * ref_h
        if low == "bottom":
            return ref_h
        return _parse_css_length_or_pct(tok, ref_h, font, allow_unitless, root_font, root_vw, root_vh)

    if len(tokens) == 1:
        k0 = kind_of(tokens[0])
        if k0 == "v":
            dy = eval_y(tokens[0])
            return (ref_x + 0.5 * ref_w, ref_y + dy) if dy is not None else None
        dx = eval_x(tokens[0])
        return (ref_x + dx, ref_y + 0.5 * ref_h) if dx is not None else None

    if len(tokens) == 3:
        if allow_unitless and _is_css_calc(tokens[2]):
            return None
        if _parse_css_length_only(tokens[2], font, allow_unitless, root_font, root_vw, root_vh) is None:
            return None

    k0, k1 = kind_of(tokens[0]), kind_of(tokens[1])
    if k0 in ("h", "c", "l") and k1 in ("v", "c", "l"):
        dx, dy = eval_x(tokens[0]), eval_y(tokens[1])
    elif (k0 == "v" and k1 in ("h", "c")) or (k0 == "c" and k1 == "h"):
        dx, dy = eval_x(tokens[1]), eval_y(tokens[0])
    else:
        return None
    if dx is None or dy is None:
        return None
    return (ref_x + dx, ref_y + dy)


def _parse_css_transform_box(val: str) -> str | None:
    s = _trim_svg_ws(val)
    if not s.isascii():
        return None
    low = _ascii_lower(s)
    if low in ("view-box", "initial", "unset", "revert"):
        return "view-box"
    if low in ("fill-box", "content-box"):
        return "fill-box"
    if low in ("stroke-box", "border-box"):
        return "stroke-box"
    return None


def _is_valid_css_transform(val: str) -> bool:
    return _parse_css_transform_list(val, 100.0, 100.0, 16.0)[0]


def _is_valid_css_transform_origin(val: str) -> bool:
    return _parse_css_transform_origin(val, 0.0, 0.0, 100.0, 100.0, 16.0, False) is not None


def _is_valid_css_transform_box(val: str) -> bool:
    return _parse_css_transform_box(val) is not None


def _parse_css_translate_prop(
    val: str,
    ref_w: float,
    ref_h: float,
    font: float,
    root_font: float = 16.0,
    root_vw: float = 300.0,
    root_vh: float = 150.0,
) -> tuple[bool, list[float] | None]:
    """Parse CSS Transforms 2 `translate` property into a 4x4 column-major matrix."""
    s = _trim_svg_ws(val)
    if not s:
        return (False, None)
    low = _ascii_lower(s) if s.isascii() else ""
    if low in ("none", "initial", "unset", "revert", "inherit"):
        return (True, None)
    toks = _split_top_level_ws(s)
    if not toks or len(toks) > 3:
        return (False, None)
    tx = _parse_css_length_or_pct(toks[0], ref_w, font, False, root_font, root_vw, root_vh)
    ty = _parse_css_length_or_pct(toks[1], ref_h, font, False, root_font, root_vw, root_vh) if len(toks) >= 2 else 0.0
    tz = _parse_css_length_only(toks[2], font, False, root_font, root_vw, root_vh) if len(toks) == 3 else 0.0
    if tx is None or ty is None or tz is None:
        return (False, None)
    if not (math.isfinite(tx) and math.isfinite(ty) and math.isfinite(tz)):
        return (False, None)
    return (True, [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, tx, ty, tz, 1.0])


def _parse_css_turn(raw: str) -> float | None:
    """The angle of the `rotate` property, which takes no bare 0, unlike `rotate()`."""
    return None if _parse_svg_number_strict(raw) is not None else _parse_css_angle_deg(raw)


def _parse_css_rotate_prop(val: str) -> tuple[bool, list[float] | None]:
    """Parse CSS Transforms 2 `rotate` property into a 4x4 column-major matrix."""
    s = _trim_svg_ws(val)
    if not s:
        return (False, None)
    low = _ascii_lower(s) if s.isascii() else ""
    if low in ("none", "initial", "unset", "revert", "inherit"):
        return (True, None)
    toks = _split_top_level_ws(s)
    if not toks:
        return (False, None)
    if len(toks) == 1:
        deg = _parse_css_turn(toks[0])
        if deg is None:
            return (False, None)
        return (True, _m4_rotate3d(0.0, 0.0, 1.0, deg))
    if len(toks) == 2:
        axes = {"x": (1.0, 0.0, 0.0), "y": (0.0, 1.0, 0.0), "z": (0.0, 0.0, 1.0)}
        t0, t1 = _ascii_lower(toks[0]), _ascii_lower(toks[1])
        if t0 in axes:
            deg = _parse_css_turn(toks[1])
            if deg is None:
                return (False, None)
            ax, ay, az = axes[t0]
            return (True, _m4_rotate3d(ax, ay, az, deg))
        if t1 in axes:
            deg = _parse_css_turn(toks[0])
            if deg is None:
                return (False, None)
            ax, ay, az = axes[t1]
            return (True, _m4_rotate3d(ax, ay, az, deg))
        return (False, None)
    if len(toks) == 4:
        deg = _parse_css_turn(toks[3])
        if deg is not None:
            rx = _parse_css_number_arg(toks[0])
            ry = _parse_css_number_arg(toks[1])
            rz = _parse_css_number_arg(toks[2])
            if rx is not None and ry is not None and rz is not None:
                return (True, _m4_rotate3d(rx, ry, rz, deg))
        deg = _parse_css_turn(toks[0])
        if deg is not None:
            rx = _parse_css_number_arg(toks[1])
            ry = _parse_css_number_arg(toks[2])
            rz = _parse_css_number_arg(toks[3])
            if rx is not None and ry is not None and rz is not None:
                return (True, _m4_rotate3d(rx, ry, rz, deg))
        return (False, None)
    return (False, None)


def _parse_css_scale_prop(val: str) -> tuple[bool, list[float] | None]:
    """Parse CSS Transforms 2 `scale` property into a 4x4 column-major matrix."""
    s = _trim_svg_ws(val)
    if not s:
        return (False, None)
    low = _ascii_lower(s) if s.isascii() else ""
    if low in ("none", "initial", "unset", "revert", "inherit"):
        return (True, None)
    toks = _split_top_level_ws(s)
    if not toks or len(toks) > 3:
        return (False, None)
    sx = _parse_css_scale_arg(toks[0])
    sy = _parse_css_scale_arg(toks[1]) if len(toks) >= 2 else sx
    sz = _parse_css_scale_arg(toks[2]) if len(toks) == 3 else 1.0
    if sx is None or sy is None or sz is None:
        return (False, None)
    if not (math.isfinite(sx) and math.isfinite(sy) and math.isfinite(sz)):
        return (False, None)
    return (True, [sx, 0.0, 0.0, 0.0, 0.0, sy, 0.0, 0.0, 0.0, 0.0, sz, 0.0, 0.0, 0.0, 0.0, 1.0])


def _is_valid_css_translate(val: str) -> bool:
    return _parse_css_translate_prop(val, 100.0, 100.0, 16.0)[0]


def _is_valid_css_rotate(val: str) -> bool:
    return _parse_css_rotate_prop(val)[0]


def _is_valid_css_scale(val: str) -> bool:
    return _parse_css_scale_prop(val)[0]


def _stroke_unit_vec(dx: float, dy: float) -> tuple[float, float] | None:
    length = math.hypot(dx, dy)
    if length <= 1e-12:
        return None
    return (dx / length, dy / length)


def _stroke_cubic_eval(p0: float, p1: float, p2: float, p3: float, t: float) -> float:
    mt = 1.0 - t
    return mt * mt * mt * p0 + 3.0 * mt * mt * t * p1 + 3.0 * mt * t * t * p2 + t * t * t * p3


def _stroke_cubic_extrema(p0: float, p1: float, p2: float, p3: float) -> list[float]:
    a = 3.0 * (-p0 + 3.0 * p1 - 3.0 * p2 + p3)
    b = 6.0 * (p0 - 2.0 * p1 + p2)
    c = 3.0 * (p1 - p0)
    out: list[float] = []
    if abs(a) < 1e-12:
        if abs(b) > 1e-12:
            t = -c / b
            if 0.0 < t < 1.0:
                out.append(t)
        return out
    disc = b * b - 4.0 * a * c
    if disc < 0.0:
        return out
    s = math.sqrt(disc)
    for t in ((-b - s) / (2.0 * a), (-b + s) / (2.0 * a)):
        if 0.0 < t < 1.0:
            out.append(t)
    return out


def _stroke_subpaths_bbox(
    subpaths: list[tuple[list[tuple], bool, tuple[float, float], bool]],
    sw: float,
    cap: str,
    join: str,
    ml: float,
) -> tuple[float, float, float, float] | None:
    """User-unit bounding box of a stroked path outline (caps, joins, miter limit).

    Mirrors Rust `foreign::stroke_subpaths_bbox` and Swift `strokeSubpathsBBox`.
    """
    h = sw * 0.5
    min_x = float("inf")
    min_y = float("inf")
    max_x = float("-inf")
    max_y = float("-inf")
    any_pt = False

    def add_pt(x: float, y: float) -> None:
        nonlocal min_x, min_y, max_x, max_y, any_pt
        if x < min_x:
            min_x = x
        if x > max_x:
            max_x = x
        if y < min_y:
            min_y = y
        if y > max_y:
            max_y = y
        any_pt = True

    def add_semicircle(px: float, py: float, dx: float, dy: float) -> None:
        nx, ny = -dy, dx
        add_pt(px + h * nx, py + h * ny)
        add_pt(px - h * nx, py - h * ny)
        if dx > 0.0:
            add_pt(px + h, py)
        if dx < 0.0:
            add_pt(px - h, py)
        if dy > 0.0:
            add_pt(px, py + h)
        if dy < 0.0:
            add_pt(px, py - h)

    def add_cap(px: float, py: float, dx: float, dy: float) -> None:
        nx, ny = -dy, dx
        if cap == "square":
            cx, cy = px + h * dx, py + h * dy
            add_pt(cx + h * nx, cy + h * ny)
            add_pt(cx - h * nx, cy - h * ny)
        elif cap == "round":
            add_semicircle(px, py, dx, dy)
        else:
            add_pt(px + h * nx, py + h * ny)
            add_pt(px - h * nx, py - h * ny)

    def add_join(px: float, py: float, t1: tuple[float, float], t2: tuple[float, float]) -> None:
        cross = t1[0] * t2[1] - t1[1] * t2[0]
        dot = t1[0] * t2[0] + t1[1] * t2[1]
        if abs(cross) <= 1e-12:
            if dot < 0.0 and join == "round":
                add_semicircle(px, py, t1[0], t1[1])
            return
        side = -1.0 if cross > 0.0 else 1.0
        u1x, u1y = side * (-t1[1]), side * t1[0]
        u2x, u2y = side * (-t2[1]), side * t2[0]
        if join == "miter":
            one_plus_dot = 1.0 + dot
            if one_plus_dot > 1e-12 and ml >= 1.0 and math.sqrt(2.0 / one_plus_dot) <= ml + 1e-12:
                add_pt(px + h * (u1x + u2x) / one_plus_dot, py + h * (u1y + u2y) / one_plus_dot)
        elif join == "round":
            for cx, cy in ((1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)):
                c1 = u1x * cy - u1y * cx
                c2 = cx * u2y - cy * u2x
                if (cross > 0.0 and c1 >= -1e-12 and c2 >= -1e-12) or (
                    cross < 0.0 and c1 <= 1e-12 and c2 <= 1e-12
                ):
                    add_pt(px + h * cx, py + h * cy)

    def add_cubic_sample(
        p0: tuple[float, float],
        p1: tuple[float, float],
        p2: tuple[float, float],
        p3: tuple[float, float],
        t: float,
    ) -> None:
        mt = 1.0 - t
        dx = 3.0 * mt * mt * (p1[0] - p0[0]) + 6.0 * mt * t * (p2[0] - p1[0]) + 3.0 * t * t * (p3[0] - p2[0])
        dy = 3.0 * mt * mt * (p1[1] - p0[1]) + 6.0 * mt * t * (p2[1] - p1[1]) + 3.0 * t * t * (p3[1] - p2[1])
        u = _stroke_unit_vec(dx, dy)
        if u is None:
            return
        px = _stroke_cubic_eval(p0[0], p1[0], p2[0], p3[0], t)
        py = _stroke_cubic_eval(p0[1], p1[1], p2[1], p3[1], t)
        nx, ny = -u[1], u[0]
        add_pt(px + h * nx, py + h * ny)
        add_pt(px - h * nx, py - h * ny)

    for segs, closed, anchor, has_draw in subpaths:
        nz: list[tuple] = []
        for seg in segs:
            if seg[0] == "L":
                p0, p1 = seg[1], seg[2]
                t = _stroke_unit_vec(p1[0] - p0[0], p1[1] - p0[1])
                if t is not None:
                    nz.append(("L", p0, p1, t, t))
            else:
                p0, p1, p2, p3 = seg[1], seg[2], seg[3], seg[4]
                ts = None
                for q in (p1, p2, p3):
                    ts = _stroke_unit_vec(q[0] - p0[0], q[1] - p0[1])
                    if ts is not None:
                        break
                te = None
                for q in (p2, p1, p0):
                    te = _stroke_unit_vec(p3[0] - q[0], p3[1] - q[1])
                    if te is not None:
                        break
                if ts is not None and te is not None:
                    nz.append(("C", p0, p1, p2, p3, ts, te))

        if not nz:
            if (closed or has_draw) and cap in ("round", "square"):
                add_pt(anchor[0] - h, anchor[1] - h)
                add_pt(anchor[0] + h, anchor[1] + h)
            continue

        for item in nz:
            if item[0] == "L":
                _, p0, p1, ts, _ = item
                nx, ny = -ts[1], ts[0]
                add_pt(p0[0] + h * nx, p0[1] + h * ny)
                add_pt(p0[0] - h * nx, p0[1] - h * ny)
                add_pt(p1[0] + h * nx, p1[1] + h * ny)
                add_pt(p1[0] - h * nx, p1[1] - h * ny)
            else:
                _, p0, p1, p2, p3, ts, te = item
                n0x, n0y = -ts[1], ts[0]
                n1x, n1y = -te[1], te[0]
                add_pt(p0[0] + h * n0x, p0[1] + h * n0y)
                add_pt(p0[0] - h * n0x, p0[1] - h * n0y)
                add_pt(p3[0] + h * n1x, p3[1] + h * n1y)
                add_pt(p3[0] - h * n1x, p3[1] - h * n1y)
                for t in _stroke_cubic_extrema(p0[0], p1[0], p2[0], p3[0]):
                    add_cubic_sample(p0, p1, p2, p3, t)
                for t in _stroke_cubic_extrema(p0[1], p1[1], p2[1], p3[1]):
                    add_cubic_sample(p0, p1, p2, p3, t)
                for k in range(1, 32):
                    add_cubic_sample(p0, p1, p2, p3, k / 32.0)

        for i in range(len(nz) - 1):
            a = nz[i]
            b = nz[i + 1]
            p_join = a[2] if a[0] == "L" else a[4]
            add_join(p_join[0], p_join[1], a[-1], b[-2])

        if closed:
            a = nz[-1]
            b = nz[0]
            add_join(b[1][0], b[1][1], a[-1], b[-2])
        else:
            first = nz[0]
            last = nz[-1]
            p_start = first[1]
            p_end = last[2] if last[0] == "L" else last[4]
            add_cap(p_start[0], p_start[1], -first[-2][0], -first[-2][1])
            add_cap(p_end[0], p_end[1], last[-1][0], last[-1][1])

    if not any_pt:
        return None
    return (min_x, min_y, max_x - min_x, max_y - min_y)


def _union_bbox(
    a: tuple[float, float, float, float] | None,
    b: tuple[float, float, float, float] | None,
) -> tuple[float, float, float, float] | None:
    if a is None:
        return b
    if b is None:
        return a
    x0 = min(a[0], b[0])
    y0 = min(a[1], b[1])
    x1 = max(a[0] + a[2], b[0] + b[2])
    y1 = max(a[1] + a[3], b[1] + b[3])
    return (x0, y0, x1 - x0, y1 - y0)


def _path_fill_and_subpaths(
    cmds: tuple,
    inv: float,
) -> tuple[tuple[float, float, float, float] | None, list[tuple[list[tuple], bool, tuple[float, float], bool]]]:
    """Coalesce consecutive MoveTo commands and compute both the path fill bbox
    and normalized subpaths in user units (matching Chrome/Skia)."""
    clean: list = []
    for c in cmds:
        if isinstance(c, MoveTo) and clean and isinstance(clean[-1], MoveTo):
            clean[-1] = c
        else:
            clean.append(c)

    subpaths: list[tuple[list[tuple], bool, tuple[float, float], bool]] = []
    segs: list[tuple] = []
    anchor: tuple[float, float] | None = None
    cur = (0.0, 0.0)
    has_draw = False
    has_line = False
    has_curve = False

    for cmd in clean:
        if isinstance(cmd, MoveTo):
            if anchor is not None:
                subpaths.append((segs, False, anchor, has_draw))
            p = (cmd.x * inv, cmd.y * inv)
            anchor = p
            cur = p
            segs = []
            has_draw = False
        elif isinstance(cmd, LineTo):
            if anchor is None:
                anchor = cur
            p = (cmd.x * inv, cmd.y * inv)
            segs.append(("L", cur, p))
            cur = p
            has_draw = True
            has_line = True
        elif isinstance(cmd, CurveTo):
            if anchor is None:
                anchor = cur
            p1 = (cmd.x1 * inv, cmd.y1 * inv)
            p2 = (cmd.x2 * inv, cmd.y2 * inv)
            p3 = (cmd.x * inv, cmd.y * inv)
            segs.append(("C", cur, p1, p2, p3))
            cur = p3
            has_draw = True
            has_curve = True
        elif isinstance(cmd, QuadTo):
            if anchor is None:
                anchor = cur
            q1 = (cmd.x1 * inv, cmd.y1 * inv)
            p3 = (cmd.x * inv, cmd.y * inv)
            p1 = (cur[0] + (2.0 / 3.0) * (q1[0] - cur[0]), cur[1] + (2.0 / 3.0) * (q1[1] - cur[1]))
            p2 = (p3[0] + (2.0 / 3.0) * (q1[0] - p3[0]), p3[1] + (2.0 / 3.0) * (q1[1] - p3[1]))
            segs.append(("C", cur, p1, p2, p3))
            cur = p3
            has_draw = True
            has_curve = True
        elif isinstance(cmd, ClosePath):
            if anchor is not None:
                if cur != anchor:
                    segs.append(("L", cur, anchor))
                subpaths.append((segs, True, anchor, has_draw))
                cur = anchor
                segs = []
                anchor = None
                has_draw = False
    if anchor is not None:
        subpaths.append((segs, False, anchor, has_draw))

    min_x = float("inf")
    min_y = float("inf")
    max_x = float("-inf")
    max_y = float("-inf")
    any_f = False

    def add_f(x: float, y: float) -> None:
        nonlocal min_x, min_y, max_x, max_y, any_f
        if x < min_x:
            min_x = x
        if x > max_x:
            max_x = x
        if y < min_y:
            min_y = y
        if y > max_y:
            max_y = y
        any_f = True

    for sgs, closed, anc, hd in subpaths:
        # Two MoveTo in a row are one, so only the last can stand alone.
        is_lone_m = (not closed) and (not hd)
        if is_lone_m and has_line and not has_curve:
            continue
        add_f(anc[0], anc[1])
        for seg in sgs:
            if seg[0] == "L":
                add_f(seg[1][0], seg[1][1])
                add_f(seg[2][0], seg[2][1])
            else:
                _, p0, p1, p2, p3 = seg
                add_f(p0[0], p0[1])
                add_f(p3[0], p3[1])
                for t in _stroke_cubic_extrema(p0[0], p1[0], p2[0], p3[0]):
                    add_f(_stroke_cubic_eval(p0[0], p1[0], p2[0], p3[0], t),
                          _stroke_cubic_eval(p0[1], p1[1], p2[1], p3[1], t))
                for t in _stroke_cubic_extrema(p0[1], p1[1], p2[1], p3[1]):
                    add_f(_stroke_cubic_eval(p0[0], p1[0], p2[0], p3[0], t),
                          _stroke_cubic_eval(p0[1], p1[1], p2[1], p3[1], t))

    fill_box = (min_x, min_y, max_x - min_x, max_y - min_y) if any_f else None
    return fill_box, subpaths


def _node_ref_bbox(
    root: ET.Element,
    include_stroke: bool,
    unit: float,
    by_id: dict[str, ET.Element] | None = None,
) -> tuple[float, float, float, float] | None:
    """Iterative user-unit bounding box of a settled XML node (for `transform-box: fill-box|stroke-box`).
    A group's box is that of its children, each level's boxed in turn, as Chrome has it.
    Follows live `<use>` targets via `by_id` (Row 866)."""
    # The outline of a stroke that draws nothing is at 0,0 and has no size.
    nothing = (0.0, 0.0, 0.0, 0.0)

    def leaf_box(node: ET.Element) -> tuple[float, float, float, float] | None:
        tag = _strip_ns(node.tag)
        sw = 0.0
        cap = "butt"
        join = "miter"
        ml = 4.0
        active_stroke = False
        if include_stroke:
            st = _trim_svg_ws(node.attrib.get("stroke") or "")
            if st and _ascii_lower(st) != "none":
                raw_sw = node.attrib.get("stroke-width")
                sw_v = _parse_svg_number_strict(_trim_svg_ws(raw_sw)) if raw_sw is not None else None
                sw = 1.0 if sw_v is None else sw_v
                if sw > 0.0:
                    active_stroke = True
                    raw_cap = _ascii_lower(_trim_svg_ws(node.attrib.get("stroke-linecap") or ""))
                    if raw_cap in ("round", "square"):
                        cap = raw_cap
                    raw_join = _ascii_lower(_trim_svg_ws(node.attrib.get("stroke-linejoin") or ""))
                    if raw_join in ("round", "bevel"):
                        join = raw_join
                    raw_ml = node.attrib.get("stroke-miterlimit")
                    ml_v = _parse_svg_number_strict(_trim_svg_ws(raw_ml)) if raw_ml is not None else None
                    if ml_v is not None:
                        ml = ml_v

        if tag == "rect":
            x = _parse_svg_number(node.attrib.get("x")) or 0.0
            y = _parse_svg_number(node.attrib.get("y")) or 0.0
            w = max(0.0, _parse_svg_number(node.attrib.get("width")) or 0.0)
            h = max(0.0, _parse_svg_number(node.attrib.get("height")) or 0.0)
            if active_stroke and w > 0.0 and h > 0.0:
                half = sw * 0.5
                return (x - half, y - half, w + sw, h + sw)
            return (x, y, w, h)
        if tag == "circle":
            cx = _parse_svg_number(node.attrib.get("cx")) or 0.0
            cy = _parse_svg_number(node.attrib.get("cy")) or 0.0
            r = max(0.0, _parse_svg_number(node.attrib.get("r")) or 0.0)
            if active_stroke and r > 0.0:
                half = sw * 0.5
                return (cx - r - half, cy - r - half, 2.0 * r + sw, 2.0 * r + sw)
            return (cx - r, cy - r, 2.0 * r, 2.0 * r)
        if tag == "ellipse":
            cx = _parse_svg_number(node.attrib.get("cx")) or 0.0
            cy = _parse_svg_number(node.attrib.get("cy")) or 0.0
            rx = max(0.0, _parse_svg_number(node.attrib.get("rx")) or 0.0)
            ry = max(0.0, _parse_svg_number(node.attrib.get("ry")) or 0.0)
            if active_stroke and rx > 0.0 and ry > 0.0:
                half = sw * 0.5
                return (cx - rx - half, cy - ry - half, 2.0 * rx + sw, 2.0 * ry + sw)
            return (cx - rx, cy - ry, 2.0 * rx, 2.0 * ry)
        if tag == "line":
            x1 = _parse_svg_number(node.attrib.get("x1")) or 0.0
            y1 = _parse_svg_number(node.attrib.get("y1")) or 0.0
            x2 = _parse_svg_number(node.attrib.get("x2")) or 0.0
            y2 = _parse_svg_number(node.attrib.get("y2")) or 0.0
            if active_stroke:
                return _stroke_subpaths_bbox([([("L", (x1, y1), (x2, y2))], False, (x1, y1), True)], sw, cap, join, ml) or nothing
            return (min(x1, x2), min(y1, y2), abs(x2 - x1), abs(y2 - y1))
        if tag in ("polyline", "polygon"):
            nums = _points_numbers(node.attrib.get("points") or "")
            n_pts = len(nums) // 2
            if n_pts < 1:
                return None
            if not active_stroke:
                xs = nums[0 : 2 * n_pts : 2]
                ys = nums[1 : 2 * n_pts : 2]
                min_x, max_x = min(xs), max(xs)
                min_y, max_y = min(ys), max(ys)
                return (min_x, min_y, max_x - min_x, max_y - min_y)
            closed = tag == "polygon"
            if not closed and n_pts < 2:
                return nothing
            pts = [(nums[2 * i], nums[2 * i + 1]) for i in range(n_pts)]
            segs: list[tuple] = [("L", pts[i], pts[i + 1]) for i in range(n_pts - 1)]
            if closed and n_pts >= 2 and pts[-1] != pts[0]:
                segs.append(("L", pts[-1], pts[0]))
            return _stroke_subpaths_bbox([(segs, closed, pts[0], True)], sw, cap, join, ml) or nothing
        if tag == "path":
            d_str = node.attrib.get("d") or ""
            cmds = _parse_path_d(d_str)
            if not cmds:
                return None
            inv = (1.0 / unit) if unit > 0.0 else 1.0
            fill_box, subpaths = _path_fill_and_subpaths(cmds, inv)
            if not active_stroke:
                return fill_box
            sb = _stroke_subpaths_bbox(subpaths, sw, cap, join, ml)
            if sb is not None:
                return _union_bbox(sb, fill_box)
            if fill_box is not None and (fill_box[2] > 0.0 or fill_box[3] > 0.0):
                return fill_box
            return nothing
        return None

    root_tag = _strip_ns(root.tag)
    if root_tag in _SETTLE_SHAPES:
        return leaf_box(root)

    def flat(b: tuple[float, float, float, float]) -> bool:
        return b[2] <= 0.0 or b[3] <= 0.0

    # One frame a group or live `<use>`: its children still to come, its transform,
    # its box so far, and the `<use>` target id entered (if any).
    active_uses: list[str] = []
    if root_tag == "use":
        tid = _use_href_id(root)
        target = by_id.get(tid) if (tid is not None and by_id is not None) else None
        if target is None:
            return None
        active_uses.append(tid)
        frames: list[list] = [[iter((target,)), None, None, tid]]
    else:
        frames = [[iter(root), None, None, None]]
    while True:
        nd = next(frames[-1][0], None)
        if nd is None:
            _, tf, box, uid = frames.pop()
            if uid is not None:
                active_uses.pop()
            if not frames:
                return box
        else:
            tag = _strip_ns(nd.tag)
            if (
                tag in _FLATTEN_NON_VISUAL_TAGS
                or tag == "symbol"
                or _ascii_lower(_trim_svg_ws(nd.attrib.get("display") or "")) == "none"
            ):
                continue
            tf = _parse_transform_str(nd.attrib["transform"], scale_lengths=False) if "transform" in nd.attrib else None
            if tag == "use":
                tid = _use_href_id(nd)
                target = by_id.get(tid) if (tid is not None and by_id is not None) else None
                if target is not None and tid not in active_uses and len(active_uses) < 16:
                    active_uses.append(tid)
                    frames.append([iter((target,)), tf, None, tid])
                continue
            if tag not in _SETTLE_SHAPES:
                frames.append([iter(nd), tf, None, None])
                continue
            box = leaf_box(nd)
            if box is not None and tag in ("rect", "circle", "ellipse") and flat(box):
                continue
        if box is None:
            continue
        box = _transform_aabb(box, tf)
        so_far = frames[-1][2]
        # A stroke box with no area gives way to the next one, whatever that is.
        if so_far is None or (include_stroke and flat(so_far)):
            frames[-1][2] = box
        elif not (include_stroke and flat(box)):
            frames[-1][2] = _union_bbox(so_far, box)


_DEFAULT_PARENT_TF = (None, ("initial",), "view-box", None, None, None)


def _resolve_css_transform_box_val(raw_box: str | None, parent_tbox: str) -> str:
    if raw_box is None:
        return "view-box"
    s = _trim_svg_ws(raw_box)
    if _ascii_lower(s) == "inherit":
        return parent_tbox
    return _parse_css_transform_box(s) or "view-box"


def _resolve_css_origin_token(
    raw: str, font: float, allow_unitless: bool, parent_origin, is_root: bool
):
    s = _trim_svg_ws(raw)
    if not s:
        return None
    if s.isascii():
        low = _ascii_lower(s)
        if low in ("initial", "unset"):
            return ("initial",)
        if low == "revert":
            return ("initial",) if is_root else ("zero",)
        if low == "inherit":
            return parent_origin
    if _parse_css_transform_origin(s, 0.0, 0.0, 100.0, 100.0, 16.0, allow_unitless, 16.0, 100.0, 100.0) is not None:
        return ("css", s, font, allow_unitless)
    return None


def _resolve_node_origin(
    css_origin: str | None, attr_origin: str | None, font: float, parent_origin, is_root: bool
):
    default_origin = ("initial",) if is_root else ("zero",)
    if css_origin is not None:
        got = _resolve_css_origin_token(css_origin, font, False, parent_origin, is_root)
        if got is not None:
            return got
    if attr_origin is not None:
        got = _resolve_css_origin_token(attr_origin, font, True, parent_origin, is_root)
        if got is not None:
            return got
    return default_origin


def _resolve_css_translate_val(css_tr: str | None, font: float, parent_tr):
    if css_tr is None:
        return None
    s = _trim_svg_ws(css_tr)
    if s.isascii():
        low = _ascii_lower(s)
        if low == "inherit":
            return parent_tr
        if low in ("none", "initial", "unset", "revert"):
            return None
    return (s, font) if _is_valid_css_translate(s) else None


def _resolve_css_rotate_val(css_rot: str | None, parent_rot):
    if css_rot is None:
        return None
    s = _trim_svg_ws(css_rot)
    if s.isascii():
        low = _ascii_lower(s)
        if low == "inherit":
            return parent_rot
        if low in ("none", "initial", "unset", "revert"):
            return None
    return s if _is_valid_css_rotate(s) else None


def _resolve_css_scale_val(css_sc: str | None, parent_sc):
    if css_sc is None:
        return None
    s = _trim_svg_ws(css_sc)
    if s.isascii():
        low = _ascii_lower(s)
        if low == "inherit":
            return parent_sc
        if low in ("none", "initial", "unset", "revert"):
            return None
    return s if _is_valid_css_scale(s) else None


def _node_needs_bbox_transform(node: ET.Element, parent_tf=None) -> bool:
    pt = parent_tf if parent_tf is not None else _DEFAULT_PARENT_TF
    tb = _resolve_css_transform_box_val(node.attrib.get(_CSS_TRANSFORM_BOX_ATTR), pt[2])
    return tb in ("fill-box", "stroke-box")


def _node_inherited_transform_value(
    node: ET.Element, font: float, parent_tf, is_root: bool = False
):
    """Return this node's computed transform properties handed down to children
    that declare `inherit`: `(transform, origin, tbox, translate, rotate, scale)`."""
    pt = parent_tf if parent_tf is not None else _DEFAULT_PARENT_TF
    p_tf, p_origin, p_box, p_tr, p_rot, p_sc = pt
    css_tf = node.attrib.get(_CSS_TRANSFORM_ATTR)
    next_tf = None
    if css_tf is not None:
        s = _trim_svg_ws(css_tf)
        low = _ascii_lower(s) if s.isascii() else ""
        if low == "inherit":
            next_tf = p_tf
        elif low in ("none", "initial", "unset", "revert"):
            next_tf = None
        elif _is_valid_css_transform(css_tf):
            next_tf = ("css", css_tf, font)
        else:
            raw_attr = node.attrib.get("transform")
            if raw_attr is not None:
                m = _parse_transform_str(raw_attr, scale_lengths=False)
                if m is not None:
                    next_tf = ("matrix", m)
    else:
        raw_attr = node.attrib.get("transform")
        if raw_attr is not None:
            m = _parse_transform_str(raw_attr, scale_lengths=False)
            if m is not None:
                next_tf = ("matrix", m)
    next_origin = _resolve_node_origin(
        node.attrib.get(_CSS_TRANSFORM_ORIGIN_ATTR),
        node.attrib.get("transform-origin"),
        font,
        p_origin,
        is_root,
    )
    next_box = _resolve_css_transform_box_val(node.attrib.get(_CSS_TRANSFORM_BOX_ATTR), p_box)
    next_tr = _resolve_css_translate_val(node.attrib.get(_CSS_TRANSLATE_ATTR), font, p_tr)
    next_rot = _resolve_css_rotate_val(node.attrib.get(_CSS_ROTATE_ATTR), p_rot)
    next_sc = _resolve_css_scale_val(node.attrib.get(_CSS_SCALE_ATTR), p_sc)
    return (next_tf, next_origin, next_box, next_tr, next_rot, next_sc)


def _settle_transform(
    node: ET.Element,
    ref_w: float,
    ref_h: float,
    font: float,
    unit: float,
    root_font: float = 16.0,
    parent_tf=None,
    root_vw: float = 300.0,
    root_vh: float = 150.0,
    by_id: dict[str, ET.Element] | None = None,
) -> None:
    """Resolve CSS `translate`, `rotate`, `scale`, `transform`, `transform-origin`,
    and `transform-box` into a plain SVG `transform` attribute."""
    if not any(k in node.attrib for k in _CSS_TRANSFORM_PENDING_ATTRS):
        return
    pt = parent_tf if parent_tf is not None else _DEFAULT_PARENT_TF
    p_tf, p_origin, p_box, p_tr, p_rot, p_sc = pt
    css_tf = node.attrib.pop(_CSS_TRANSFORM_ATTR, None)
    css_origin = node.attrib.pop(_CSS_TRANSFORM_ORIGIN_ATTR, None)
    css_box = node.attrib.pop(_CSS_TRANSFORM_BOX_ATTR, None)
    css_tr = node.attrib.pop(_CSS_TRANSLATE_ATTR, None)
    css_rot = node.attrib.pop(_CSS_ROTATE_ATTR, None)
    css_sc = node.attrib.pop(_CSS_SCALE_ATTR, None)
    attr_origin = node.attrib.pop("transform-origin", None)

    tbox = _resolve_css_transform_box_val(css_box, p_box)
    if tbox == "fill-box":
        rx, ry, rw, rh = _node_ref_bbox(node, False, unit, by_id) or (0.0, 0.0, 0.0, 0.0)
    elif tbox == "stroke-box":
        rx, ry, rw, rh = _node_ref_bbox(node, True, unit, by_id) or (0.0, 0.0, 0.0, 0.0)
    else:
        rx, ry, rw, rh = (0.0, 0.0, ref_w, ref_h)

    tf: Transform | None
    if css_tf is not None:
        if _ascii_lower(_trim_svg_ws(css_tf)) == "inherit":
            if p_tf is None:
                tf = None
            elif p_tf[0] == "matrix":
                tf = p_tf[1]
            else:
                ok, parsed = _parse_css_transform_list(p_tf[1], rw, rh, p_tf[2], root_font, root_vw, root_vh)
                tf = parsed if ok else None
        else:
            ok, parsed = _parse_css_transform_list(css_tf, rw, rh, font, root_font, root_vw, root_vh)
            if ok:
                tf = parsed
            else:
                raw_attr = node.attrib.get("transform")
                tf = _parse_transform_str(raw_attr, scale_lengths=False) if raw_attr is not None else None
    else:
        raw_attr = node.attrib.get("transform")
        tf = _parse_transform_str(raw_attr, scale_lengths=False) if raw_attr is not None else None

    # CSS Transforms 2 §4: compose translate * rotate * scale * transform in 4x4.
    acc: list[float] | None = None
    eff_tr = _resolve_css_translate_val(css_tr, font, p_tr)
    if eff_tr is not None:
        ok, m = _parse_css_translate_prop(eff_tr[0], rw, rh, eff_tr[1], root_font, root_vw, root_vh)
        if ok and m is not None:
            acc = m if acc is None else _m4_mul(acc, m)
    eff_rot = _resolve_css_rotate_val(css_rot, p_rot)
    if eff_rot is not None:
        ok, m = _parse_css_rotate_prop(eff_rot)
        if ok and m is not None:
            acc = m if acc is None else _m4_mul(acc, m)
    eff_sc = _resolve_css_scale_val(css_sc, p_sc)
    if eff_sc is not None:
        ok, m = _parse_css_scale_prop(eff_sc)
        if ok and m is not None:
            acc = m if acc is None else _m4_mul(acc, m)
    if tf is not None:
        m_tf = [tf.a, tf.b, 0.0, 0.0, tf.c, tf.d, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, tf.e, tf.f, 0.0, 1.0]
        acc = m_tf if acc is None else _m4_mul(acc, m_tf)

    if acc is None:
        node.attrib.pop("transform", None)
        return

    tf = Transform(a=acc[0], b=acc[1], c=acc[4], d=acc[5], e=acc[12], f=acc[13])
    if not all(math.isfinite(x) for x in (tf.a, tf.b, tf.c, tf.d, tf.e, tf.f)):
        node.attrib.pop("transform", None)
        return

    eff_origin = _resolve_node_origin(css_origin, attr_origin, font, p_origin, False)
    if eff_origin[0] == "initial":
        origin = (rx + 0.5 * rw, ry + 0.5 * rh)
    elif eff_origin[0] == "css":
        origin = _parse_css_transform_origin(
            eff_origin[1], rx, ry, rw, rh, eff_origin[2], eff_origin[3], root_font, root_vw, root_vh
        ) or (rx, ry)
    else:
        origin = (rx, ry)

    ox, oy = origin
    if ox != 0.0 or oy != 0.0:
        tf = tf.around_point(ox, oy)
    node.attrib["transform"] = f"matrix({tf.a!r},{tf.b!r},{tf.c!r},{tf.d!r},{tf.e!r},{tf.f!r})"

# SVG 2 geometry properties (§4.2). Mirrors Rust `GEOMETRY_PROPERTIES` and Swift `geometryProperties`.
_CSS_GEOMETRY_PROPERTIES: frozenset[str] = frozenset({
    "x", "y", "width", "height", "cx", "cy", "r", "rx", "ry", "d",
})
_CSS_GEOMETRY_LENGTH_UNITS: frozenset[str] = frozenset({
    "", "px", "in", "cm", "mm", "q", "pt", "pc", "%",
    "em", "rem", "ex", "rex", "ch", "rch", "ic", "ric", "lh", "rlh", "cap", "rcap",
    "vw", "vh", "vi", "vb", "vmin", "vmax",
    "svw", "svh", "svi", "svb", "svmin", "svmax",
    "lvw", "lvh", "lvi", "lvb", "lvmin", "lvmax",
    "dvw", "dvh", "dvi", "dvb", "dvmin", "dvmax",
    "cqw", "cqh", "cqi", "cqb", "cqmin", "cqmax",
})


def _css_geometry_applies(tag: str, prop: str, outermost: bool) -> bool:
    """As Chrome has it: of a drawing only the outermost takes its size from CSS
    (one inside another keeps its attributes), and of a use only the place."""
    if prop in ("x", "y", "width", "height"):
        if tag == "svg":
            return outermost and prop in ("width", "height")
        if tag == "use":
            return prop in ("x", "y")
        return tag in ("rect", "image", "foreignObject")
    if prop in ("cx", "cy"):
        return tag in ("circle", "ellipse")
    if prop == "r":
        return tag == "circle"
    if prop in ("rx", "ry"):
        return tag in ("rect", "ellipse")
    if prop == "d":
        return tag == "path"
    return False


_CSS_HEX_ESCAPE_RE = re.compile(r"([0-9a-fA-F]{1,6})(?:\r\n|[ \t\n\f\r])?")
_CSS_LINE_END_RE = re.compile(r"\r\n|[\n\f\r]")


def _parse_css_path_d(raw: str) -> str | None:
    s = _trim_svg_ws(raw)
    if _ascii_lower(s) == "none":
        return ""
    if len(s) < 6 or _ascii_lower(s[:5]) != "path(" or not s.endswith(")"):
        return None
    inner = _trim_svg_ws(s[5:-1])
    if len(inner) < 2 or inner[0] not in ("'", '"') or inner[-1] != inner[0]:
        return None
    quote = inner[0]
    body = inner[1:-1]
    out: list[str] = []
    i = 0
    n = len(body)
    while i < n:
        c = body[i]
        i += 1
        if c == "\\":
            if i >= n:
                return None
            # One to six hex digits, and one white space after them, name a letter by
            # its number; a line end is dropped; any other letter is itself.
            if m := _CSS_HEX_ESCAPE_RE.match(body, i):
                code = int(m.group(1), 16)
                if code > 0x10FFFF:
                    return None
                out.append(chr(code))
                i = m.end()
            elif m := _CSS_LINE_END_RE.match(body, i):
                i = m.end()
            else:
                out.append(body[i])
                i += 1
        elif c == quote or c in ("\n", "\r", "\f"):
            return None
        else:
            out.append(c)
    # A path that is not whole: the attribute keeps what stands before a fault, CSS refuses it all.
    path = "".join(out)
    return path if _read_path_d(path)[1] else None


def _is_valid_css_geometry_length(raw: str, non_negative: bool, calc_allow_unitless: bool = True) -> bool:
    s = _trim_svg_ws(raw)
    if _is_css_calc(s):
        return (
            _eval_css_calc(
                s,
                mode="length",
                whole=100.0,
                font=16.0,
                root_font=16.0,
                root_vw=100.0,
                root_vh=100.0,
                allow_unitless=calc_allow_unitless,
                allow_pct=True,
            )
            is not None
        )
    n = len(s)
    i = 0
    if i < n and s[i] in "+-":
        i += 1
    int_start = i
    while i < n and "0" <= s[i] <= "9":
        i += 1
    has_digits = i > int_start
    if i < n and s[i] == ".":
        i += 1
        frac_start = i
        while i < n and "0" <= s[i] <= "9":
            i += 1
        has_digits = has_digits or (i > frac_start)
    if not has_digits:
        return False
    if i < n and s[i] in "eE":
        j = i + 1
        if j < n and s[j] in "+-":
            j += 1
        exp_start = j
        while j < n and "0" <= s[j] <= "9":
            j += 1
        if j > exp_start:
            i = j
    v = _parse_svg_number_strict(s[:i])
    if v is None:
        return False
    if non_negative and v < 0.0:
        return False
    return _ascii_lower(s[i:]) in _CSS_GEOMETRY_LENGTH_UNITS


def _css_geometry_initial(prop: str) -> str:
    return "" if prop == "d" else "0" if prop in ("x", "y", "cx", "cy", "r") else "auto"


def _resolve_css_geometry_value(
    prop: str, raw: str, parent_geom: dict[str, str] | None = None
) -> str | None:
    s = _trim_svg_ws(raw)
    low = _ascii_lower(s)
    if low == "inherit":
        if parent_geom is not None and prop in parent_geom:
            return parent_geom[prop]
        return _css_geometry_initial(prop)
    # None of the ten is inherited by default, so `unset` and `revert` are the initial value too.
    if low in ("initial", "unset", "revert"):
        return _css_geometry_initial(prop)
    if prop == "d":
        return _parse_css_path_d(s)
    if prop in ("width", "height", "rx", "ry") and low == "auto":
        return "auto"
    non_negative = prop in ("width", "height", "r", "rx", "ry")
    calc_allow_unitless = prop not in ("width", "height")
    return s if _is_valid_css_geometry_length(s, non_negative, calc_allow_unitless) else None


def _css_string_end(s: str, start: int) -> int:
    """Return index just past a CSS quoted string starting at `s[start]`.
    Follows CSS Syntax 3 §4.3.5: backslash escapes the next char (or CRLF);
    an unescaped line end terminates a `<bad-string-token>` before the line end;
    EOF closes the string."""
    quote = s[start]
    i = start + 1
    n = len(s)
    while i < n:
        c = s[i]
        if c == "\\":
            if i + 1 < n:
                if s[i + 1] == "\r" and i + 2 < n and s[i + 2] == "\n":
                    i += 3
                else:
                    i += 2
            else:
                i += 1
        elif c == quote:
            return i + 1
        elif c in ("\n", "\r", "\f"):
            return i
        else:
            i += 1
    return n


def _is_ascii_alnum_or_us(c: str) -> bool:
    o = ord(c)
    return (48 <= o <= 57) or (65 <= o <= 90) or (97 <= o <= 122) or o == 95


def _css_unquoted_url_end(s: str, i: int) -> int | None:
    """If `s[i:]` starts an unquoted `url(...)` token (not preceded by an ident/escape/`#`/`@`
    char and not followed by optional whitespace + quote), return index past its closing `)`
    (consuming any bad-url remnants including quotes without starting a CSS string); else `None`."""
    n = len(s)
    if s[i + 3:i + 4] != "(" or _ascii_lower(s[i:i + 3]) != "url":
        return None
    if i > 0 and (_is_css_ident_char(s[i - 1]) or s[i - 1] in ("\\", "#", "@")):
        return None
    j = i + 4
    while j < n and s[j] in _SVG_WS:
        j += 1
    if j < n and s[j] in ("'", '"'):
        return None
    while j < n:
        ch = s[j]
        if ch == "\\":
            j = _skip_css_escape(s, j)
        elif ch == ")":
            return j + 1
        else:
            j += 1
    return n


_CSS_TOK_SEP: str = _SVG_WS + "\x01"
_CSS_BLOCK_TOK_RE = re.compile(r"""[\\'"()\[\]{}]|[uU][rR][lL]\(""")
_CSS_DECL_SPLIT_TOK_RE = re.compile(r"""[\\'"()\[\]{};]|[uU][rR][lL]\(""")
_CSS_CUSTOM_VALID_SPECIAL_RE = re.compile(r"""[\\'"()\[\]{};!<]|[uU][rR][lL]\(|[vV][aA][rR]\(|[eE][nN][vV]\(|[aA][tT][tT][rR]\(""")
_CSS_MAYBE_SUBST_RE = re.compile(r"""\\|[vV][aA][rR]\(|[eE][nN][vV]\(|[aA][tT][tT][rR]\(""")


def _trim_css_tok_sep(s: str) -> str:
    return s.strip(_CSS_TOK_SEP)


def _strip_css_comments(s: str) -> str:
    """Strip CSS `/*...*/` comments outside quoted strings and unquoted `url(...)`
    (CSS Syntax 3 §4.3.2/§4.3.6), preserving a non-whitespace token boundary `\\x01`
    where two tokens would otherwise merge (e.g. `2/**/n`, `@media/**/screen`, `@property/**/--p`)."""
    if "/*" not in s:
        return s
    out: list[str] = []
    i = 0
    n = len(s)
    while i < n:
        c = s[i]
        if c in ("'", '"'):
            end = _css_string_end(s, i)
            out.append(s[i:end])
            i = end
        elif c in ("u", "U"):
            u_end = _css_unquoted_url_end(s, i)
            if u_end is not None:
                out.append(s[i:u_end])
                i = u_end
            else:
                out.append(c)
                i += 1
        elif c == "/" and i + 1 < n and s[i + 1] == "*":
            prev_ch = s[i - 1] if i > 0 else ""
            end = s.find("*/", i + 2)
            if end < 0:
                break
            nxt_i = end + 2
            nxt_ch = s[nxt_i] if nxt_i < n else ""
            prev_word = bool(prev_ch) and (_is_ascii_alnum_or_us(prev_ch) or prev_ch == "-" or ord(prev_ch) >= 0x80)
            nxt_word = bool(nxt_ch) and (_is_ascii_alnum_or_us(nxt_ch) or nxt_ch in ("-", "\\", "(", "%") or ord(nxt_ch) >= 0x80)
            if prev_word and nxt_word:
                out.append("\x01")
            i = nxt_i
        else:
            out.append(c)
            i += 1
    return "".join(out)


def _skip_css_escape(s: str, i: int) -> int:
    """Advance past a CSS backslash escape at `s[i] == '\\\\'` (handling CRLF)."""
    n = len(s)
    if i + 2 < n and s[i + 1] == "\r" and s[i + 2] == "\n":
        return i + 3
    return min(i + 2, n)


def _css_close_open_eof(s: str) -> str:
    """CSS Syntax Level 3 EOF auto-closing of unclosed strings, unquoted `url(...)`,
    and open `(`, `[`, `{` delimiters on a comment-stripped CSS string."""
    stack: list[str] = []
    unclosed_quote = ""
    drop_trailing_bs = False
    replace_trailing_bs = False
    unclosed_url = False
    i = 0
    n = len(s)
    pairs = {"(": ")", "[": "]", "{": "}"}
    while i < n:
        c = s[i]
        if c == "\\":
            if i + 1 >= n:
                replace_trailing_bs = True
                break
            i = _skip_css_escape(s, i)
            continue
        if c in ("'", '"'):
            q = c
            j = i + 1
            closed = False
            while j < n:
                ch = s[j]
                if ch == "\\":
                    if j + 1 >= n:
                        drop_trailing_bs = True
                        j = n
                        break
                    de = _css_decode_escape(s, j)
                    j = de[1] if de is not None else _skip_css_escape(s, j)
                elif ch == q:
                    j += 1
                    closed = True
                    break
                elif ch in ("\n", "\r", "\x0c"):
                    closed = True
                    break
                else:
                    j += 1
            if not closed:
                unclosed_quote = q
                break
            i = j
            continue
        if c in ("u", "U"):
            u_end = _css_unquoted_url_end(s, i)
            if u_end is not None:
                if u_end == n and s[-1] != ")" and _css_scan_unquoted_url(s, i + 3) != -1:
                    unclosed_url = True
                    break
                i = u_end
                continue
        if c in pairs:
            stack.append(pairs[c])
        elif c in (")", "]", "}"):
            if stack and stack[-1] == c:
                stack.pop()
        i += 1
    if drop_trailing_bs:
        base = s[:-1]
    elif replace_trailing_bs:
        base = s[:-1] + "\ufffd"
    else:
        base = s
    return base + unclosed_quote + (")" if unclosed_url else "") + "".join(reversed(stack))


def _split_css_declarations(body: str) -> list[str]:
    """Split a CSS declaration list on `;` outside quoted strings, escapes, and balanced delimiters."""
    clean = _strip_css_comments(body)
    items: list[str] = []
    start = 0
    i = 0
    n = len(clean)
    stack: list[str] = []
    search = _CSS_DECL_SPLIT_TOK_RE.search
    while i < n:
        m = search(clean, i)
        if m is None:
            break
        i = m.start()
        c = clean[i]
        if c == "\\":
            i = _skip_css_escape(clean, i)
        elif c in ("'", '"'):
            i = _css_string_end(clean, i)
        elif c in ("u", "U"):
            u_end = _css_unquoted_url_end(clean, i)
            if u_end is not None:
                i = u_end
            else:
                stack.append(")")
                i += 4
        elif c == "(":
            stack.append(")")
            i += 1
        elif c == "[":
            stack.append("]")
            i += 1
        elif c == "{":
            stack.append("}")
            i += 1
        elif c in (")", "]", "}"):
            if stack and stack[-1] == c:
                stack.pop()
            i += 1
        elif c == ";" and not stack:
            items.append(clean[start:i])
            start = i + 1
            i += 1
        else:
            i += 1
    items.append(clean[start:])
    return items


def _strip_top_level_important(value: str) -> tuple[str, bool]:
    """Strip trailing `!important` only when `!` is at top level (outside quotes,
    escapes, and `(...)`)."""
    i = 0
    n = len(value)
    paren = 0
    last_bang = -1
    while i < n:
        c = value[i]
        if c == "\\":
            i = _skip_css_escape(value, i)
        elif c in ("'", '"'):
            i = _css_string_end(value, i)
        elif c == "(":
            paren += 1
            i += 1
        elif c == ")":
            if paren > 0:
                paren -= 1
            i += 1
        elif c == "!" and paren == 0:
            last_bang = i
            i += 1
        else:
            i += 1
    if last_bang >= 0 and _ascii_lower(_trim_svg_ws(value[last_bang + 1:])) == "important":
        return (_trim_svg_ws(value[:last_bang]), True)
    return (value, False)


def _css_decode_escape(s: str, pos: int) -> tuple[str, int] | None:
    """Decode one CSS escape starting at `s[pos] == '\\'` (CSS Syntax 3 §4.3.7)."""
    n = len(s)
    i = pos + 1
    if i >= n:
        return ("\uFFFD", n)
    c = s[i]
    if c in ("\n", "\r", "\f"):
        return None
    if c in "0123456789abcdefABCDEF":
        end = min(n, i + 6)
        j = i
        while j < end and s[j] in "0123456789abcdefABCDEF":
            j += 1
        code = int(s[i:j], 16)
        if j < n:
            if s[j] == "\r" and j + 1 < n and s[j + 1] == "\n":
                j += 2
            elif s[j] in (" ", "\t", "\n", "\r", "\f"):
                j += 1
        ch = "\uFFFD" if (code == 0 or code > 0x10FFFF or 0xD800 <= code <= 0xDFFF) else chr(code)
        return (ch, j)
    return (c, i + 1)


def _css_parse_ident_at(s: str, pos: int) -> tuple[str, int] | None:
    """Parse one CSS identifier starting at `s[pos]`, decoding backslash escapes."""
    n = len(s)
    i = pos
    if i >= n:
        return None
    out: list[str] = []
    if s[i] == "-":
        out.append("-")
        i += 1
        if i >= n:
            return None
        if s[i] == "-":
            out.append("-")
            i += 1
        elif s[i] == "\\":
            dec = _css_decode_escape(s, i)
            if dec is None:
                return None
            out.append(dec[0])
            i = dec[1]
        elif _is_css_ident_start(s[i]):
            out.append(s[i])
            i += 1
        else:
            return None
    elif s[i] == "\\":
        dec = _css_decode_escape(s, i)
        if dec is None:
            return None
        out.append(dec[0])
        i = dec[1]
    elif _is_css_ident_start(s[i]):
        out.append(s[i])
        i += 1
    else:
        return None
    while i < n:
        c = s[i]
        if c == "\\":
            dec = _css_decode_escape(s, i)
            if dec is None:
                return None
            out.append(dec[0])
            i = dec[1]
        elif _is_css_ident_char(c):
            out.append(c)
            i += 1
        else:
            break
    return ("".join(out), i)


def _css_parse_string_at(s: str, pos: int) -> tuple[str, int] | None:
    """Parse one CSS quoted string starting at `s[pos]`, decoding escapes."""
    n = len(s)
    if pos >= n or s[pos] not in ("'", '"'):
        return None
    quote = s[pos]
    i = pos + 1
    out: list[str] = []
    while i < n:
        c = s[i]
        if c == quote:
            return ("".join(out), i + 1)
        if c in ("\n", "\r", "\f"):
            return None
        if c == "\\":
            if i + 1 < n and s[i + 1] in ("\n", "\r", "\f"):
                if s[i + 1] == "\r" and i + 2 < n and s[i + 2] == "\n":
                    i += 3
                else:
                    i += 2
                continue
            dec = _css_decode_escape(s, i)
            if dec is None:
                return None
            out.append(dec[0])
            i = dec[1]
        else:
            out.append(c)
            i += 1
    return ("".join(out), n)


def _css_unescape_ident_preserve_case(raw: str) -> str:
    s = _trim_svg_ws(raw)
    if "\\" not in s:
        return s
    parsed = _css_parse_ident_at(s, 0)
    if parsed is not None and parsed[1] == len(s):
        return parsed[0]
    return s


def _css_unescape_prop_name(raw: str) -> str:
    return _ascii_lower(_css_unescape_ident_preserve_case(raw))


def _css_scan_unquoted_url(val: str, lparen_idx: int) -> int | None:
    """Validate an unquoted `url(...)` token starting at `lparen_idx` (`'('`).
    Returns the index past `')'` (or `len(val)` on EOF), `None` if quoted `url('...')`
    (so caller handles as normal parens), or `-1` if `<bad-url-token>`."""
    n = len(val)
    j = lparen_idx + 1
    while j < n and val[j] in _SVG_WS:
        j += 1
    if j < n and val[j] in ("'", '"'):
        return None
    while j < n and val[j] != ")" and val[j] not in _SVG_WS:
        ch = val[j]
        o = ord(ch)
        if ch in ("'", '"', "(") or o < 0x20 or o == 0x7F:
            return -1
        if ch == "\\":
            if j + 1 >= n or val[j + 1] in ("\n", "\r", "\x0c"):
                return -1
            j = _skip_css_escape(val, j)
        else:
            j += 1
    while j < n and val[j] in _SVG_WS:
        j += 1
    if j < n and val[j] != ")":
        return -1
    return j + 1 if j < n else n


def _css_custom_prop_value_valid(val: str) -> bool:
    return _css_validate_var_syntax(val)


def _css_is_valid_custom_prop_name(raw: str) -> str | None:
    s = raw.strip(_CSS_TOK_SEP)
    parsed = _css_parse_ident_at(s, 0)
    if parsed is None or parsed[1] != len(s):
        return None
    ident = parsed[0]
    if ident.startswith("--") and len(ident) > 2:
        return ident
    return None


def _parse_css_declarations(body: str, include_unread_css: bool = False) -> list[tuple[str, str, bool]]:
    """Parse `prop: value [!important]; ...`, keeping presentation, geometry, and custom properties."""
    out: list[tuple[str, str, bool]] = []
    for item in _split_css_declarations(body):
        colon = item.find(":")
        if colon < 0:
            continue
        raw_prop = item[:colon]
        custom_name = _css_is_valid_custom_prop_name(raw_prop)
        if custom_name is not None:
            value, important = _strip_top_level_important(_trim_svg_ws(item[colon + 1:]))
            if _css_validate_var_syntax(value):
                out.append((custom_name, value, important))
            continue
        prop = _css_unescape_prop_name(raw_prop)
        value, important = _strip_top_level_important(_trim_svg_ws(item[colon + 1:]))
        if not value or (
            prop != "font"
            and prop not in _CSS_PRESENTATION_PROPERTIES
            and prop not in _CSS_GEOMETRY_PROPERTIES
            and not (include_unread_css and prop in _UNREAD_BROWSER_CSS_ONLY_PROPS)
        ):
            continue
        out.append((prop, value, important))
    return out


def _strip_presentation_from_style(style: str) -> str:
    kept: list[str] = []
    for item in _split_css_declarations(style):
        s = _trim_svg_ws(item)
        if not s:
            continue
        colon = s.find(":")
        if colon < 0:
            continue
        if _css_is_valid_custom_prop_name(s[:colon]) is not None:
            continue
        prop = _css_unescape_prop_name(s[:colon])
        if prop == "font" or prop in _CSS_PRESENTATION_PROPERTIES or prop in _CSS_GEOMETRY_PROPERTIES:
            continue
        kept.append(s)
    return "; ".join(kept)


def _split_css_selector_list(s: str) -> list[str]:
    """Split a CSS selector list on `,` outside `(...)`, `[...]`, quotes, and escapes."""
    out: list[str] = []
    start = 0
    i = 0
    n = len(s)
    paren = 0
    bracket = 0
    while i < n:
        c = s[i]
        if c == "\\":
            i = _skip_css_escape(s, i)
        elif c in ("'", '"'):
            i = _css_string_end(s, i)
        elif c == "(":
            paren += 1
            i += 1
        elif c == ")":
            if paren > 0:
                paren -= 1
            i += 1
        elif c == "[":
            bracket += 1
            i += 1
        elif c == "]":
            if bracket > 0:
                bracket -= 1
            i += 1
        elif c == "," and paren == 0 and bracket == 0:
            out.append(s[start:i])
            start = i + 1
            i += 1
        else:
            i += 1
    out.append(s[start:])
    return out


def _find_css_matching_paren(s: str, open_idx: int) -> int:
    """Return index of matching `)` for `s[open_idx] == '('`, or -1."""
    depth = 1
    i = open_idx + 1
    n = len(s)
    while i < n:
        c = s[i]
        if c == "\\":
            i = _skip_css_escape(s, i)
        elif c in ("'", '"'):
            i = _css_string_end(s, i)
        elif c == "(":
            depth += 1
            i += 1
        elif c == ")":
            depth -= 1
            if depth == 0:
                return i
            i += 1
        else:
            i += 1
    return -1


def _clamp_css_i32(val: int) -> int:
    if val > 2147483647:
        return 2147483647
    if val < -2147483648:
        return -2147483648
    return val


def _css_decode_escapes_in_text(s: str) -> str | None:
    if "\\" not in s:
        return s
    out: list[str] = []
    i = 0
    n = len(s)
    while i < n:
        if s[i] == "\\":
            dec = _css_decode_escape(s, i)
            if dec is None:
                return None
            out.append(dec[0])
            i = dec[1]
        else:
            out.append(s[i])
            i += 1
    return "".join(out)


def _parse_an_plus_b(raw: str) -> tuple[int, int] | None:
    dec = _css_decode_escapes_in_text(_trim_svg_ws(raw))
    if dec is None:
        return None
    s = _ascii_lower(_trim_svg_ws(dec))
    if not s:
        return None
    if s == "odd":
        return (2, 1)
    if s == "even":
        return (2, 0)
    ni = s.find("n")
    if ni < 0:
        if re.fullmatch(r"[+-]?[0-9]+", s):
            return (0, _clamp_css_i32(int(s)))
        return None
    a_str = s[:ni]
    if a_str in ("", "+"):
        a = 1
    elif a_str == "-":
        a = -1
    elif re.fullmatch(r"[+-]?[0-9]+", a_str):
        a = _clamp_css_i32(int(a_str))
    else:
        return None
    after_n = s[ni + 1:]
    b_str = _trim_svg_ws(after_n)
    if not b_str:
        return (a, 0)
    m = re.fullmatch(r"([+-])[ \t\n\f\r]*([0-9]+)", b_str)
    if not m:
        return None
    b_raw = int(m.group(2))
    # Chrome tokenizes `n-<digits>` (no spaces around `-`) as an <ident-token>
    # whose integer part must fit signed 32-bit int; reject overflow there.
    if m.group(1) == "-" and after_n.startswith("-") and not any(ch in _SVG_WS for ch in after_n):
        if b_raw > 2147483647:
            return None
    b = _clamp_css_i32(-b_raw if m.group(1) == "-" else b_raw)
    return (a, b)


def _split_nth_of_clause(arg: str) -> tuple[str, str | None]:
    """Split `<An+B> [of <selector-list>]` at top-level `of` keyword."""
    n = len(arg)
    i = 0
    paren = 0
    bracket = 0
    while i < n:
        c = arg[i]
        if c == "\\":
            i = _skip_css_escape(arg, i)
        elif c in ("'", '"'):
            i = _css_string_end(arg, i)
        elif c == "(":
            paren += 1
            i += 1
        elif c == ")":
            if paren > 0:
                paren -= 1
            i += 1
        elif c == "[":
            bracket += 1
            i += 1
        elif c == "]":
            if bracket > 0:
                bracket -= 1
            i += 1
        elif (
            paren == 0
            and bracket == 0
            and i > 0
            and arg[i - 1] in _SVG_WS
            and i + 2 < n
            and arg[i:i + 2] == "of"
            and not _is_css_ident_char(arg[i + 2])
        ):
            return (arg[:i], arg[i + 2:])
        else:
            i += 1
    return (arg, None)


def _parse_css_attr_matcher(
    s: str,
    pos: int,
    ns_map: dict[str, str] | None = None,
) -> tuple[tuple[str, str, str, str, str, bool], int] | None:
    """Parse `[[ns|]attr [op val [i]]]` starting at `s[pos] == '['`.
    Returns `((ns_kind, ns_uri, name, op, val, ci), next_pos)`."""
    n = len(s)
    i = pos + 1
    while i < n and s[i] in _SVG_WS:
        i += 1
    ns_kind = "none"
    ns_uri = ""
    if i + 1 < n and s[i] == "*" and s[i + 1] == "|":
        ns_kind = "any"
        i += 2
        parsed_name = _css_parse_ident_at(s, i)
        if parsed_name is None:
            return None
        name, i = parsed_name
    elif i < n and s[i] == "|":
        ns_kind = "none"
        i += 1
        parsed_name = _css_parse_ident_at(s, i)
        if parsed_name is None:
            return None
        name, i = parsed_name
    else:
        parsed_first = _css_parse_ident_at(s, i)
        if parsed_first is None:
            return None
        first_ident, next_i = parsed_first
        if next_i < n and s[next_i] == "|" and (next_i + 1 >= n or s[next_i + 1] != "="):
            if ns_map is None or first_ident not in ns_map:
                return None
            ns_kind = "uri"
            ns_uri = ns_map[first_ident]
            parsed_name = _css_parse_ident_at(s, next_i + 1)
            if parsed_name is None:
                return None
            name, i = parsed_name
        else:
            name, i = first_ident, next_i
    while i < n and s[i] in _SVG_WS:
        i += 1
    if i < n and s[i] == "]":
        return ((ns_kind, ns_uri, name, "", "", False), i + 1)
    if i >= n:
        return None
    if s[i] == "=":
        op = "="
        i += 1
    elif i + 1 < n and s[i] in "~|^$*" and s[i + 1] == "=":
        op = s[i:i + 2]
        i += 2
    else:
        return None
    while i < n and s[i] in _SVG_WS:
        i += 1
    if i >= n:
        return None
    if s[i] in ("'", '"'):
        parsed_val = _css_parse_string_at(s, i)
    else:
        parsed_val = _css_parse_ident_at(s, i)
    if parsed_val is None:
        return None
    val, i = parsed_val
    while i < n and s[i] in _SVG_WS:
        i += 1
    if i < n and s[i] in ("i", "I"):
        j = i + 1
        while j < n and s[j] in _SVG_WS:
            j += 1
        if j < n and s[j] == "]":
            return ((ns_kind, ns_uri, name, op, val, True), j + 1)
        return None
    if i < n and s[i] == "]":
        return ((ns_kind, ns_uri, name, op, val, False), i + 1)
    return None


_CSS_STD_PSEUDO_ELEMENTS: frozenset[str] = frozenset({
    "before", "after", "first-line", "first-letter", "selection",
    "marker", "placeholder", "backdrop", "file-selector-button",
    "target-text", "spelling-error", "grammar-error",
    "view-transition", "cue", "search-text", "scroll-marker",
    "details-content", "picker-icon", "checkmark", "column",
    "scroll-marker-group",
})
_CSS_FUNC_PSEUDO_ELEMENTS: frozenset[str] = frozenset({
    "part", "slotted", "highlight", "view-transition-group",
    "view-transition-old", "view-transition-new", "view-transition-image-pair",
    "picker", "scroll-button", "cue",
})
_CSS_LEGACY_SINGLE_COLON_PSEUDO_ELEMENTS: frozenset[str] = frozenset({
    "before", "after", "first-line", "first-letter",
})
_CSS_STATIC_FALSE_PSEUDO_CLASSES: frozenset[str] = frozenset({
    "hover", "active", "focus", "focus-visible", "focus-within",
    "visited", "target", "checked", "disabled", "enabled", "link",
    "any-link", "indeterminate", "placeholder-shown", "default",
    "valid", "invalid", "in-range", "out-of-range", "required",
    "optional", "autofill", "fullscreen", "modal",
    "read-only", "read-write", "target-current", "user-valid", "user-invalid",
    "popover-open", "open", "playing", "paused", "muted", "seeking",
    "buffering", "stalled", "volume-locked", "picture-in-picture",
    "host", "past", "current", "future",
    "-webkit-any-link", "-webkit-autofill", "-webkit-full-screen", "-webkit-drag",
    "window-inactive", "horizontal", "vertical",
    "active-view-transition", "corner-present",
})


def _parse_css_selector(
    sel: str,
    namespaces: dict[str, str] | None = None,
    *,
    allow_leading_combinator: bool = False,
    depth: int = 0,
    in_has: bool = False,
    in_is_or_has: bool = False,
    forbid_pseudo_elem: bool = False,
    parent_steps: list[list[dict]] | None = None,
    parent_weight: int = 0,
    flags: list[bool] | None = None,
    forgiving: bool = True,
) -> tuple[list[dict], int, str] | None:
    """Parse one CSS selector into `(steps, specificity_weight, leading_combinator)`.
    Mirrors Rust `parse_selector` and Swift `parseSelector`."""
    if depth > 16:
        return None
    ns_map = namespaces or {}
    s = _trim_svg_ws(sel)
    if not s:
        return None
    n = len(s)
    i = 0
    lead_comb = " "
    if allow_leading_combinator and s[i] in (">", "+", "~"):
        lead_comb = s[i]
        if flags is not None:
            flags[2] = True
        i += 1
        while i < n and s[i] in _SVG_WS:
            i += 1
        if i >= n:
            return None
    steps: list[dict] = []
    weight = 0
    while True:
        comb = " "
        if steps:
            if s[i] in (">", "+", "~"):
                comb = s[i]
                i += 1
                while i < n and s[i] in _SVG_WS:
                    i += 1
                if i >= n:
                    return None
        start_i = i
        if not in_is_or_has and "" in ns_map:
            ns_kind, ns_uri = "uri", ns_map[""]
        else:
            ns_kind, ns_uri = "any", ""
        explicit_type_or_ns = False
        tag: str | None = None
        ids: list[str] = []
        classes: list[str] = []
        attrs: list[tuple[str, str, str, str, str, bool]] = []
        pseudos: list[tuple] = []

        if i < n and s[i] == "|":
            ns_kind = "none"
            ns_uri = ""
            explicit_type_or_ns = True
            i += 1
            if i < n and s[i] == "*":
                i += 1
            else:
                pt = _css_parse_ident_at(s, i)
                if pt is None:
                    return None
                tag, i = pt
                weight += 1
        elif i + 1 < n and s[i] == "*" and s[i + 1] == "|":
            ns_kind = "any"
            ns_uri = ""
            explicit_type_or_ns = True
            i += 2
            if i < n and s[i] == "*":
                i += 1
            else:
                pt = _css_parse_ident_at(s, i)
                if pt is None:
                    return None
                tag, i = pt
                weight += 1
        elif i < n and s[i] == "*":
            if "" in ns_map:
                ns_kind, ns_uri = "uri", ns_map[""]
            explicit_type_or_ns = True
            i += 1
        else:
            pt = _css_parse_ident_at(s, i)
            if pt is not None:
                ident, next_i = pt
                explicit_type_or_ns = True
                if next_i < n and s[next_i] == "|":
                    if ident not in ns_map:
                        return None
                    ns_kind, ns_uri = "uri", ns_map[ident]
                    i = next_i + 1
                    if i < n and s[i] == "*":
                        i += 1
                    else:
                        pt2 = _css_parse_ident_at(s, i)
                        if pt2 is None:
                            return None
                        tag, i = pt2
                        weight += 1
                else:
                    if "" in ns_map:
                        ns_kind, ns_uri = "uri", ns_map[""]
                    tag, i = ident, next_i
                    weight += 1

        saw_pseudo_elem = False
        while i < n:
            c = s[i]
            if saw_pseudo_elem:
                # Chrome allows `::before::marker` and `::before:is(...)` / `:where(...)`
                if c == ":" and i + 1 < n and s[i + 1] == ":":
                    pp = _css_parse_ident_at(s, i + 2)
                    if pp is not None and _ascii_lower(pp[0]) == "marker" and not (pp[1] < n and s[pp[1]] == "("):
                        i = pp[1]
                        weight += 1
                        continue
                elif c == ":":
                    pp = _css_parse_ident_at(s, i + 1)
                    if pp is not None and _ascii_lower(pp[0]) in ("is", "where") and pp[1] < n and s[pp[1]] == "(":
                        close_p = _find_css_matching_paren(s, pp[1])
                        if close_p < 0:
                            return None
                        i = close_p + 1
                        continue
                return None
            if c == "&":
                if not explicit_type_or_ns:
                    ns_kind, ns_uri = "any", ""
                i += 1
                if flags is not None:
                    flags[0] = True
                if parent_steps is not None:
                    pseudos.append(("is", parent_steps))
                    weight += parent_weight
                else:
                    pseudos.append(("where_scope",))
            elif c == ".":
                pc = _css_parse_ident_at(s, i + 1)
                if pc is None:
                    return None
                cls, i = pc
                classes.append(cls)
                weight += 1_000
            elif c == "#":
                pi = _css_parse_ident_at(s, i + 1)
                if pi is None:
                    return None
                nid, i = pi
                ids.append(nid)
                weight += 1_000_000
            elif c == "[":
                pa = _parse_css_attr_matcher(s, i, ns_map)
                if pa is None:
                    return None
                attrs.append(pa[0])
                i = pa[1]
                weight += 1_000
            elif c == ":":
                if i + 1 < n and s[i + 1] == ":":
                    if forbid_pseudo_elem:
                        return None
                    pp = _css_parse_ident_at(s, i + 2)
                    if pp is None:
                        return None
                    pname, next_i = pp
                    plow_pe = _ascii_lower(pname)
                    if next_i < n and s[next_i] == "(":
                        if plow_pe not in _CSS_FUNC_PSEUDO_ELEMENTS:
                            return None
                        close_p = _find_css_matching_paren(s, next_i)
                        if close_p < 0 or not _trim_svg_ws(s[next_i + 1:close_p]):
                            return None
                        i = close_p + 1
                    else:
                        if plow_pe not in _CSS_STD_PSEUDO_ELEMENTS and not plow_pe.startswith("-webkit-"):
                            return None
                        i = next_i
                    pseudos.append(("never",))
                    weight += 1
                    saw_pseudo_elem = True
                    continue
                pp = _css_parse_ident_at(s, i + 1)
                if pp is None:
                    return None
                pname, next_i = pp
                plow = _ascii_lower(pname)
                if next_i < n and s[next_i] == "(":
                    close_p = _find_css_matching_paren(s, next_i)
                    if close_p < 0:
                        return None
                    arg = s[next_i + 1:close_p]
                    i = close_p + 1
                    if plow == "not":
                        arms = _split_css_selector_list(arg)
                        parsed_arms = []
                        max_w = 0
                        for arm in arms:
                            p_arm = _parse_css_selector(arm, ns_map, depth=depth + 1, in_has=in_has, in_is_or_has=in_is_or_has, forbid_pseudo_elem=True, parent_steps=parent_steps, parent_weight=parent_weight, flags=flags, forgiving=forgiving)
                            if p_arm is None:
                                return None
                            parsed_arms.append(p_arm[0])
                            if p_arm[1] > max_w:
                                max_w = p_arm[1]
                        pseudos.append(("not", parsed_arms))
                        weight += max_w
                    elif plow in ("is", "where"):
                        arms = _split_css_selector_list(arg)
                        parsed_arms = []
                        max_w = 0
                        for arm in arms:
                            p_arm = _parse_css_selector(arm, ns_map, depth=depth + 1, in_has=in_has, in_is_or_has=True, forbid_pseudo_elem=True, parent_steps=parent_steps, parent_weight=parent_weight, flags=flags, forgiving=forgiving)
                            if p_arm is not None:
                                parsed_arms.append(p_arm[0])
                                if p_arm[1] > max_w:
                                    max_w = p_arm[1]
                            elif not forgiving:
                                return None
                        if not forgiving and not parsed_arms:
                            return None
                        pseudos.append(("is", parsed_arms))
                        if plow == "is":
                            weight += max_w
                    elif plow == "-webkit-any":
                        arms = _split_css_selector_list(arg)
                        parsed_arms = []
                        for arm in arms:
                            p_arm = _parse_css_selector(arm, ns_map, depth=depth + 1, in_has=True, in_is_or_has=in_is_or_has, forbid_pseudo_elem=True, parent_steps=parent_steps, parent_weight=parent_weight, flags=flags, forgiving=forgiving)
                            if p_arm is None or len(p_arm[0]) != 1:
                                return None
                            parsed_arms.append(p_arm[0])
                        pseudos.append(("is", parsed_arms))
                        weight += 1_000
                    elif plow == "has":
                        if in_has:
                            return None
                        arms = _split_css_selector_list(arg)
                        parsed_rel = []
                        max_w = 0
                        for arm in arms:
                            in_fl = [False, False, False] if flags is not None else None
                            p_arm = _parse_css_selector(arm, ns_map, allow_leading_combinator=True, depth=depth + 1, in_has=True, in_is_or_has=True, forbid_pseudo_elem=True, parent_steps=parent_steps, parent_weight=parent_weight, flags=in_fl, forgiving=forgiving)
                            if p_arm is None:
                                return None
                            if flags is not None and in_fl is not None:
                                flags[0] = flags[0] or in_fl[0]
                                flags[1] = flags[1] or in_fl[1]
                            parsed_rel.append((p_arm[2], p_arm[0]))
                            if p_arm[1] > max_w:
                                max_w = p_arm[1]
                        pseudos.append(("has", parsed_rel))
                        weight += max_w
                    elif plow in ("nth-child", "nth-last-child"):
                        ab_raw, of_raw = _split_nth_of_clause(arg)
                        ab = _parse_an_plus_b(ab_raw)
                        if ab is None:
                            return None
                        of_sels = None
                        of_w = 0
                        if of_raw is not None:
                            of_sels = []
                            for arm in _split_css_selector_list(of_raw):
                                p_arm = _parse_css_selector(arm, ns_map, depth=depth + 1, in_has=in_has, in_is_or_has=in_is_or_has, forbid_pseudo_elem=forbid_pseudo_elem, parent_steps=parent_steps, parent_weight=parent_weight, flags=flags, forgiving=forgiving)
                                if p_arm is None:
                                    return None
                                of_sels.append(p_arm[0])
                                if p_arm[1] > of_w:
                                    of_w = p_arm[1]
                        pseudos.append((plow, ab[0], ab[1], of_sels))
                        weight += 1_000 + of_w
                    elif plow in ("nth-of-type", "nth-last-of-type"):
                        ab = _parse_an_plus_b(arg)
                        if ab is None:
                            return None
                        pseudos.append((plow, ab[0], ab[1]))
                        weight += 1_000
                    elif plow == "lang":
                        t = _trim_svg_ws(arg)
                        if not t:
                            return None
                        pv = _css_parse_ident_at(t, 0)
                        if pv is None or pv[1] != len(t):
                            return None
                        pseudos.append(("lang", [_ascii_lower(pv[0])]))
                        weight += 1_000
                    elif plow == "dir":
                        t = _trim_svg_ws(arg)
                        if not t:
                            return None
                        pv = _css_parse_ident_at(t, 0)
                        if pv is None or pv[1] != len(t):
                            return None
                        if _ascii_lower(pv[0]) != "ltr":
                            pseudos.append(("never",))
                        weight += 1_000
                    elif plow in ("host", "host-context"):
                        p_arm = _parse_css_selector(arg, ns_map, depth=depth + 1, in_has=True, in_is_or_has=in_is_or_has, forbid_pseudo_elem=True)
                        if p_arm is None or len(p_arm[0]) != 1:
                            return None
                        pseudos.append(("never",))
                        weight += 1_000 + p_arm[1]
                    elif plow in ("state", "active-view-transition-type"):
                        t = _trim_svg_ws(arg)
                        if not t:
                            return None
                        pv = _css_parse_ident_at(t, 0)
                        if pv is None or pv[1] != len(t):
                            return None
                        pseudos.append(("never",))
                        weight += 1_000
                    else:
                        return None
                else:
                    i = next_i
                    if plow in (
                        "root", "empty", "first-child", "last-child", "only-child",
                        "first-of-type", "last-of-type", "only-of-type",
                    ):
                        pseudos.append((plow,))
                        weight += 1_000
                    elif plow == "scope":
                        pseudos.append(("scope",))
                        weight += 1_000
                        if flags is not None:
                            flags[1] = True
                    elif plow == "defined":
                        weight += 1_000
                    elif plow in _CSS_STATIC_FALSE_PSEUDO_CLASSES:
                        pseudos.append(("never",))
                        weight += 1_000
                    elif plow in _CSS_LEGACY_SINGLE_COLON_PSEUDO_ELEMENTS and not forbid_pseudo_elem:
                        pseudos.append(("never",))
                        weight += 1
                        saw_pseudo_elem = True
                    else:
                        return None
            else:
                break

        if i == start_i:
            return None
        steps.append({
            "comb": comb,
            "ns_kind": ns_kind,
            "ns_uri": ns_uri,
            "tag": tag,
            "ids": tuple(ids),
            "classes": tuple(classes),
            "attrs": tuple(attrs),
            "pseudos": tuple(pseudos),
        })
        ws_start = i
        while i < n and s[i] in _SVG_WS:
            i += 1
        if i >= n:
            return (steps, weight, lead_comb)
        if saw_pseudo_elem:
            return None
        if i == ws_start and s[i] not in (">", "+", "~"):
            return None


def _css_an_plus_b_matches(a: int, b: int, pos_1based: int) -> bool:
    if a <= -1073741824 or a >= 1073741824 or b <= -1073741824 or b >= 1073741824:
        return False
    if a == 0:
        return pos_1based == b
    diff = pos_1based - b
    return (diff % a == 0) and (diff >= 0 if a > 0 else diff <= 0)


def _css_attr_val_matches(got: str, op: str, want: str, ci: bool) -> bool:
    if not op:
        return True
    if ci:
        got = _ascii_lower(got)
        want = _ascii_lower(want)
    if op == "=":
        return got == want
    if op == "~=":
        if not want or any(ch in _SVG_WS for ch in want):
            return False
        return want in _split_svg_ws(got)
    if op == "|=":
        return got == want or got.startswith(want + "-")
    if op == "^=":
        return bool(want) and got.startswith(want)
    if op == "$=":
        return bool(want) and got.endswith(want)
    if op == "*=":
        return bool(want) and (want in got)
    return False


def _css_attr_matches(attrs: dict[tuple[str, str], str], matcher: tuple[str, str, str, str, str, bool]) -> bool:
    ns_kind, ns_uri, name, op, want, ci = matcher
    if ns_kind == "none":
        key = ("", name)
        if key not in attrs:
            return False
        return _css_attr_val_matches(attrs[key], op, want, ci)
    if ns_kind == "uri":
        key = (ns_uri, name)
        if key not in attrs:
            return False
        return _css_attr_val_matches(attrs[key], op, want, ci)
    for (_, loc), got in attrs.items():
        if loc == name and _css_attr_val_matches(got, op, want, ci):
            return True
    return False


def _css_siblings_of(dom: list[dict], nid: int) -> tuple[list[int], int]:
    p = dom[nid]["parent"]
    if p is None:
        return ([nid], 0)
    return (dom[p]["children"], dom[nid]["child_index"])


def _css_prev_sibling(dom: list[dict], nid: int) -> int | None:
    p = dom[nid]["parent"]
    if p is None:
        return None
    idx = dom[nid]["child_index"]
    return dom[p]["children"][idx - 1] if idx > 0 else None


def _css_step_matches_dom(
    step: dict,
    dom: list[dict],
    nid: int,
    cache: dict | None = None,
    scope_root: int | None = None,
) -> bool:
    node = dom[nid]
    ns_kind = step["ns_kind"]
    if ns_kind == "none":
        if node["ns"] != "":
            return False
    elif ns_kind == "uri":
        if node["ns"] != step["ns_uri"]:
            return False
    s_tag = step["tag"]
    if s_tag is not None and s_tag != node["tag"]:
        return False
    for s_id in step["ids"]:
        if s_id != node["id"]:
            return False
    e_classes = node["classes"]
    for c in step["classes"]:
        if c not in e_classes:
            return False
    e_attrs = node["attrs"]
    for am in step["attrs"]:
        if not _css_attr_matches(e_attrs, am):
            return False
    for ps in step["pseudos"]:
        kind = ps[0]
        if kind == "root":
            if node["parent"] is not None or node.get("is_shadow"):
                return False
        elif kind in ("scope", "where_scope"):
            if scope_root is None:
                if node["parent"] is not None or node.get("is_shadow"):
                    return False
            elif nid != scope_root:
                return False
        elif kind == "never":
            return False
        elif kind == "empty":
            if node["children"] or node["has_non_empty_text"]:
                return False
        elif kind == "first-child":
            _, idx = _css_siblings_of(dom, nid)
            if idx != 0:
                return False
        elif kind == "last-child":
            sibs, idx = _css_siblings_of(dom, nid)
            if idx + 1 != len(sibs):
                return False
        elif kind == "only-child":
            sibs, _ = _css_siblings_of(dom, nid)
            if len(sibs) != 1:
                return False
        elif kind in ("first-of-type", "last-of-type", "only-of-type", "nth-of-type", "nth-last-of-type"):
            pos = node["type_index"]
            total = node["type_count"]
            if kind == "first-of-type" and pos != 0:
                return False
            elif kind == "last-of-type" and pos + 1 != total:
                return False
            elif kind == "only-of-type" and total != 1:
                return False
            elif kind == "nth-of-type" and not _css_an_plus_b_matches(ps[1], ps[2], pos + 1):
                return False
            elif kind == "nth-last-of-type" and not _css_an_plus_b_matches(ps[1], ps[2], total - pos):
                return False
        elif kind in ("nth-child", "nth-last-child"):
            a, b, of_sels = ps[1], ps[2], ps[3]
            sibs, idx = _css_siblings_of(dom, nid)
            if of_sels is None:
                pos_1 = (idx + 1) if kind == "nth-child" else (len(sibs) - idx)
                if not _css_an_plus_b_matches(a, b, pos_1):
                    return False
            else:
                ck = ("of", node["parent"], id(of_sels), scope_root) if cache is not None else None
                if ck is not None and ck in cache:
                    of_map = cache[ck]
                else:
                    matched = [s for s in sibs if any(_css_selects_dom(sel_steps, dom, s, None, cache, scope_root) for sel_steps in of_sels)]
                    total_m = len(matched)
                    of_map = {s: (i_m, total_m) for i_m, s in enumerate(matched)}
                    if ck is not None:
                        cache[ck] = of_map
                entry = of_map.get(nid)
                if entry is None:
                    return False
                pos, total_m = entry
                pos_1 = (pos + 1) if kind == "nth-child" else (total_m - pos)
                if not _css_an_plus_b_matches(a, b, pos_1):
                    return False
        elif kind == "not":
            arms = ps[1]
            if cache is not None:
                ck = ("not", id(arms), nid, scope_root)
                hit = cache.get(ck)
                if hit is None:
                    hit = any(_css_selects_dom(arm, dom, nid, None, cache, scope_root) for arm in arms)
                    cache[ck] = hit
                if hit:
                    return False
            elif any(_css_selects_dom(arm, dom, nid, None, cache, scope_root) for arm in arms):
                return False
        elif kind == "is":
            arms = ps[1]
            if cache is not None:
                ck = ("is", id(arms), nid, scope_root)
                hit = cache.get(ck)
                if hit is None:
                    hit = any(_css_selects_dom(arm, dom, nid, None, cache, scope_root) for arm in arms)
                    cache[ck] = hit
                if not hit:
                    return False
            elif not any(_css_selects_dom(arm, dom, nid, None, cache, scope_root) for arm in arms):
                return False
        elif kind == "has":
            if not _css_has_matches_dom(ps[1], dom, nid, cache, scope_root):
                return False
        elif kind == "lang":
            lang = node["lang"]
            if not lang:
                return False
            ll = _ascii_lower(lang)
            if not any(ll == rng or ll.startswith(rng + "-") for rng in ps[1]):
                return False
    return True


def _css_selects_dom(
    steps: list[dict],
    dom: list[dict],
    nid: int,
    anchor: tuple[str, int] | None = None,
    cache: dict | None = None,
    scope_root: int | None = None,
) -> bool:
    """Iterative right-to-left frontier matcher over `steps` against `dom[nid]`.
    Each combinator step visits every candidate ancestor/sibling at most once,
    keeping matching O(N) per step with zero recursion (row 741)."""
    last_idx = len(steps) - 1
    if not _css_step_matches_dom(steps[last_idx], dom, nid, cache, scope_root):
        return False
    cur_set: list[int] = [nid]
    for step_idx in range(last_idx, 0, -1):
        comb = steps[step_idx]["comb"]
        prev_step = steps[step_idx - 1]
        next_set: list[int] = []
        visited: set[int] = set()
        if comb == ">":
            for cur in cur_set:
                p = dom[cur]["parent"]
                if p is not None and p not in visited:
                    visited.add(p)
                    if _css_step_matches_dom(prev_step, dom, p, cache, scope_root):
                        next_set.append(p)
        elif comb == " ":
            for cur in cur_set:
                p = dom[cur]["parent"]
                while p is not None and p not in visited:
                    visited.add(p)
                    if _css_step_matches_dom(prev_step, dom, p, cache, scope_root):
                        next_set.append(p)
                    p = dom[p]["parent"]
        elif comb == "+":
            for cur in cur_set:
                prev = _css_prev_sibling(dom, cur)
                if prev is not None and prev not in visited:
                    visited.add(prev)
                    if _css_step_matches_dom(prev_step, dom, prev, cache, scope_root):
                        next_set.append(prev)
        elif comb == "~":
            for cur in cur_set:
                prev = _css_prev_sibling(dom, cur)
                while prev is not None and prev not in visited:
                    visited.add(prev)
                    if _css_step_matches_dom(prev_step, dom, prev, cache, scope_root):
                        next_set.append(prev)
                    prev = _css_prev_sibling(dom, prev)
        if not next_set:
            return False
        cur_set = next_set
    if anchor is None:
        return True
    lead, a_nid = anchor
    if lead == ">":
        return any(dom[cur]["parent"] == a_nid for cur in cur_set)
    if lead == " ":
        visited = set()
        for cur in cur_set:
            p = dom[cur]["parent"]
            while p is not None and p not in visited:
                if p == a_nid:
                    return True
                visited.add(p)
                p = dom[p]["parent"]
        return False
    if lead == "+":
        return any(_css_prev_sibling(dom, cur) == a_nid for cur in cur_set)
    if lead == "~":
        visited = set()
        for cur in cur_set:
            prev = _css_prev_sibling(dom, cur)
            while prev is not None and prev not in visited:
                if prev == a_nid:
                    return True
                visited.add(prev)
                prev = _css_prev_sibling(dom, prev)
        return False
    return False


def _css_has_matches_dom(
    rel_list: list[tuple[str, list[dict]]],
    dom: list[dict],
    anchor_nid: int,
    cache: dict | None = None,
    scope_root: int | None = None,
) -> bool:
    for arm_idx, (lead, steps) in enumerate(rel_list):
        if lead in (" ", ">"):
            if lead == ">" and len(steps) == 1:
                for c in dom[anchor_nid]["children"]:
                    if _css_selects_dom(steps, dom, c, (lead, anchor_nid), cache, scope_root):
                        return True
            else:
                stk = list(reversed(dom[anchor_nid]["children"]))
                while stk:
                    cand = stk.pop()
                    if _css_selects_dom(steps, dom, cand, (lead, anchor_nid), cache, scope_root):
                        return True
                    kids = dom[cand]["children"]
                    if kids:
                        stk.extend(reversed(kids))
        elif lead in ("+", "~"):
            p = dom[anchor_nid]["parent"]
            if p is None:
                continue
            sibs = dom[p]["children"]
            idx = dom[anchor_nid]["child_index"]
            if idx + 1 >= len(sibs):
                continue
            if len(steps) == 1:
                if lead == "+":
                    if _css_selects_dom(steps, dom, sibs[idx + 1], (lead, anchor_nid), cache, scope_root):
                        return True
                else:
                    # O(N) across all siblings of parent p: find rightmost sibling matching steps[0].
                    ck = ("has_tilde", p, id(rel_list), arm_idx, scope_root) if cache is not None else None
                    if ck is not None and ck in cache:
                        max_idx = cache[ck]
                    else:
                        max_idx = -1
                        for si in range(len(sibs) - 1, -1, -1):
                            if _css_step_matches_dom(steps[0], dom, sibs[si], cache, scope_root):
                                max_idx = si
                                break
                        if ck is not None:
                            cache[ck] = max_idx
                    if idx < max_idx:
                        return True
            else:
                # Chained relative selectors like `:has(+ rect + ellipse)` or
                # `:has(+ rect ~ ellipse)` can end at any following sibling or
                # descendant of one; anchor verification enforces `+` on steps[0].
                stk = list(reversed(sibs[idx + 1:]))
                while stk:
                    cand = stk.pop()
                    if _css_selects_dom(steps, dom, cand, (lead, anchor_nid), cache, scope_root):
                        return True
                    kids = dom[cand]["children"]
                    if kids:
                        stk.extend(reversed(kids))
    return False


def _build_css_dom(root: ET.Element) -> list[dict]:
    """Iteratively snapshot the XML tree in pre-order DFS for CSS selector matching."""
    dom: list[dict] = []
    stack: list[tuple[ET.Element, int | None, str | None]] = [(root, None, None)]
    while stack:
        node, parent_id, inh_lang = stack.pop()
        raw_tag = node.tag
        if raw_tag.startswith("{"):
            end_ns = raw_tag.find("}")
            ns = raw_tag[1:end_ns] if end_ns > 0 else ""
            local = raw_tag[end_ns + 1:] if end_ns > 0 else raw_tag
        else:
            ns = ""
            local = raw_tag
        attrs: dict[tuple[str, str], str] = {}
        own_lang: str | None = None
        for k, v in node.attrib.items():
            if k == "xmlns" or k.startswith("{http://www.w3.org/2000/xmlns/}"):
                continue
            if k.startswith("{"):
                end_k = k.find("}")
                a_ns = k[1:end_k] if end_k > 0 else ""
                a_loc = k[end_k + 1:] if end_k > 0 else k
                attrs[(a_ns, a_loc)] = v
                if a_ns == "http://www.w3.org/XML/1998/namespace" and a_loc == "lang":
                    own_lang = v
            else:
                attrs[("", k)] = v
                if k == "lang" and own_lang is None:
                    own_lang = v
        lang = own_lang if own_lang is not None else inh_lang
        has_text = bool(node.text) or any(bool(ch.tail) for ch in node)
        nid = len(dom)
        child_idx = 0
        if parent_id is not None:
            child_idx = len(dom[parent_id]["children"])
            dom[parent_id]["children"].append(nid)
        dom.append({
            "tag": local,
            "ns": ns,
            "id": attrs.get(("", "id")),
            "classes": frozenset(_split_svg_ws(attrs.get(("", "class")) or "")),
            "attrs": attrs,
            "parent": parent_id,
            "children": [],
            "child_index": child_idx,
            "type_index": 0,
            "type_count": 1,
            "has_non_empty_text": has_text,
            "lang": lang,
        })
        kids = list(node)
        for ch in reversed(kids):
            stack.append((ch, nid, lang))
    for entry in dom:
        kids_ids = entry["children"]
        if kids_ids:
            counts: dict[tuple[str, str], int] = {}
            for cid in kids_ids:
                key = (dom[cid]["ns"], dom[cid]["tag"])
                idx_t = counts.get(key, 0)
                dom[cid]["type_index"] = idx_t
                counts[key] = idx_t + 1
            for cid in kids_ids:
                dom[cid]["type_count"] = counts[(dom[cid]["ns"], dom[cid]["tag"])]
    return dom


def _parse_css_namespace_rule(rest: str) -> tuple[tuple[str, str] | None, str]:
    """Parse `@namespace [prefix] ("uri" | url(uri));` returning `((prefix, uri), tail)`."""
    n = len(rest)
    i = 10
    while i < n and rest[i] in _CSS_TOK_SEP:
        i += 1
    prefix = ""
    if i < n and rest[i] not in ("'", '"') and not (_ascii_lower(rest[i:i + 4]) == "url("):
        pi = _css_parse_ident_at(rest, i)
        if pi is None:
            return (None, _skip_css_at_rule(rest)[0])
        prefix, i = pi
        while i < n and rest[i] in _CSS_TOK_SEP:
            i += 1
    uri: str | None = None
    if i < n and rest[i] in ("'", '"'):
        ps = _css_parse_string_at(rest, i)
        if ps is not None:
            uri, i = ps
    elif i + 4 <= n and _ascii_lower(rest[i:i + 4]) == "url(":
        close_p = _find_css_matching_paren(rest, i + 3)
        if close_p >= 0:
            inner = _trim_css_tok_sep(rest[i + 4:close_p])
            if inner and inner[0] in ("'", '"'):
                ps = _css_parse_string_at(inner, 0)
                if ps is not None and ps[1] == len(inner):
                    uri = ps[0]
            else:
                uri = _css_decode_escapes_in_text(inner)
            i = close_p + 1
    while i < n and rest[i] in _CSS_TOK_SEP:
        i += 1
    if uri is not None and i < n and rest[i] == ";":
        return ((prefix, uri), rest[i + 1:])
    return (None, _skip_css_at_rule(rest)[0])


def _find_css_block_end(s: str, open_idx: int) -> tuple[int, int]:
    """Find the matching `}` for `s[open_idx] == '{'`, skipping quoted strings,
    escapes, and nested `{...}` / `(...)` / `[...]` blocks per CSS Syntax Level 3.
    Returns `(body_end, next_idx)`. Unclosed blocks auto-close at EOF."""
    stack: list[str] = ["}"]
    i = open_idx + 1
    n = len(s)
    search = _CSS_BLOCK_TOK_RE.search
    while i < n:
        m = search(s, i)
        if m is None:
            break
        i = m.start()
        c = s[i]
        if c == "\\":
            i = _skip_css_escape(s, i)
        elif c in ("'", '"'):
            i = _css_string_end(s, i)
        elif c in ("u", "U"):
            u_end = _css_unquoted_url_end(s, i)
            if u_end is not None:
                i = u_end
            else:
                stack.append(")")
                i += 4
        elif c == "(":
            stack.append(")")
            i += 1
        elif c == "[":
            stack.append("]")
            i += 1
        elif c == "{":
            stack.append("}")
            i += 1
        elif c in (")", "]", "}"):
            if stack and stack[-1] == c:
                stack.pop()
                if not stack:
                    return (i, i + 1)
            i += 1
        else:
            i += 1
    return (n, n)


def _skip_css_at_rule(s: str) -> tuple[str, bool]:
    """Skip one at-rule starting at `s[0] == '@'`: through top-level `;` or balanced `{...}`.
    Returns `(tail, had_block)`."""
    i = 1
    n = len(s)
    paren = 0
    bracket = 0
    while i < n:
        u_end = _css_unquoted_url_end(s, i)
        if u_end is not None:
            i = u_end
            continue
        c = s[i]
        if c == "\\":
            i = _skip_css_escape(s, i)
        elif c in ("'", '"'):
            i = _css_string_end(s, i)
        elif c == "(":
            paren += 1
            i += 1
        elif c == ")":
            if paren > 0:
                paren -= 1
            i += 1
        elif c == "[":
            bracket += 1
            i += 1
        elif c == "]":
            if bracket > 0:
                bracket -= 1
            i += 1
        elif c == ";" and paren == 0 and bracket == 0:
            return (s[i + 1:], False)
        elif c == "{" and paren == 0 and bracket == 0:
            _, nxt = _find_css_block_end(s, i)
            return (s[nxt:], True)
        else:
            i += 1
    return ("", False)


_CSS_BLOCK_AT_RULES_FORBIDDING_LATE_NS: frozenset[str] = frozenset({
    "media", "supports", "font-face", "keyframes", "-webkit-keyframes",
    "page", "container", "scope", "starting-style", "property",
    "counter-style", "font-feature-values", "font-palette-values", "layer",
})

_CSS_VAR_MAX_BYTES = 65536


_CSS_REL_LEN_UNITS: frozenset[str] = frozenset({"em", "rem", "ex", "ch"})
_CSS_NUM_UNIT_RE = re.compile(r"[0-9]([a-zA-Z]+)")

_CSS_PROPERTY_TYPES: frozenset[str] = frozenset({
    "<length>", "<number>", "<percentage>", "<length-percentage>",
    "<color>", "<image>", "<url>", "<integer>", "<angle>", "<time>",
    "<resolution>", "<transform-list>", "<transform-function>", "<custom-ident>",
})


_CSS_WIDE_KW_ALL: frozenset[str] = frozenset({
    "initial", "inherit", "unset", "revert", "revert-layer",
})


def _css_wide_keyword(val: str) -> str | None:
    """If `val` is a single CSS-wide keyword identifier (including escapes like `\\69nherit`),
    return its lowercased canonical name; otherwise `None`."""
    s = _trim_svg_ws(val)
    pi = _css_parse_ident_at(s, 0)
    if pi is None or pi[1] != len(s):
        return None
    low = _ascii_lower(pi[0])
    return low if low in _CSS_WIDE_KW_ALL else None


def _css_has_relative_length_unit(s: str) -> bool:
    """True when `s` contains any font-relative length unit."""
    return any(_ascii_lower(m.group(1)) in _CSS_REL_LEN_UNITS for m in _CSS_NUM_UNIT_RE.finditer(s))


def _css_token_glue_char(c: str) -> bool:
    return c.isalnum() or c in ("_", "-", "#", ".", "+", "%") or ord(c) >= 0x80


def _css_ident_func_at(s: str, i: int, n: int, start: int = 0) -> tuple[str | None, int] | None:
    """If `s[i:n]` begins a CSS identifier (possibly with `\\` escapes) at a valid token boundary,
    return `(lowercased_fn_name_or_None, end_or_lparen_idx)`. If the ident is immediately followed
    by `'('`, `fn` is its lowercased name and the index is the `'('`; otherwise `fn` is `None` and
    the index is the end of the ident. Returns `None` if `s[i]` does not start a standalone ident."""
    c = s[i]
    if c == "\\":
        if i + 1 < n and s[i + 1] in ("\n", "\r", "\f"):
            return None
    elif not _is_css_ident_start(c):
        return None
    if i > start and (_is_css_ident_char(s[i - 1]) or s[i - 1] in ("\\", "#", "@")):
        return None
    j = i
    while j < n:
        ch = s[j]
        if ch == "\\":
            if j + 1 < n and s[j + 1] in ("\n", "\r", "\f"):
                break
            j = _skip_css_escape(s, j)
        elif _is_css_ident_char(ch):
            j += 1
        else:
            break
    if s[j:j + 1] == "(":
        pi = _css_parse_ident_at(s, i)
        if pi is not None:
            return (_ascii_lower(pi[0]), j)
    return (None, j)


def _css_find_subst_open(s: str, start: int = 0, end: int | None = None) -> tuple[int, int, str] | None:
    """Find next arbitrary substitution function (`var(`, `env(`, `attr(`, including CSS escapes
    like `v\\61r(`) outside strings/escapes/unquoted `url(...)`.
    Returns `(tok_start, lparen_idx, kind)` or `None`."""
    n = len(s) if end is None else end
    i = start
    while i < n:
        c = s[i]
        if c in ("'", '"'):
            i = _css_string_end(s, i)
            continue
        ident = _css_ident_func_at(s, i, n, start)
        if ident is not None:
            fn, j = ident
            if fn in ("var", "env", "attr"):
                return (i, j, fn)
            i = j
            continue
        if c == "\\":
            i = _skip_css_escape(s, i)
        else:
            i += 1
    return None


def _css_has_var(s: str) -> bool:
    if _CSS_MAYBE_SUBST_RE.search(s) is None:
        return False
    return _css_find_subst_open(s, 0) is not None


def _css_find_top_level_comma(s: str, lo: int, hi: int) -> int | None:
    """Return index of first top-level comma in `s[lo:hi]`, or `None`."""
    i = lo
    while i < hi:
        c = s[i]
        if c == "\\":
            i = _skip_css_escape(s, i)
        elif c == ",":
            return i
        else:
            i += 1
    return None


def _css_split_var_args(inner: str) -> tuple[str, str | None]:
    """Split `var(name [, fallback])` inner text on the first comma."""
    comma = _css_find_top_level_comma(inner, 0, len(inner))
    if comma is None:
        return (inner, None)
    return (inner[:comma], inner[comma + 1:])


def _css_validate_var_syntax(s: str) -> bool:
    """Single-pass O(n) iterative validator for CSS custom property values and
    every nested `var(...)`/`env(...)`/`attr(...)` call (including top-level
    `;`/`!` rejection inside fallbacks, bad strings, bad unquoted URLs, and
    balanced delimiters)."""
    if _CSS_CUSTOM_VALID_SPECIAL_RE.search(s) is None:
        return True
    # Context stack entries: (kind, start_idx) where kind in:
    #   "(" | "[" | "{" | "var_name" | "env_name" | "attr" | "fb"
    ctx: list[tuple[str, int]] = []
    i = 0
    n = len(s)
    search = _CSS_CUSTOM_VALID_SPECIAL_RE.search
    while i < n:
        c = s[i]
        top_kind = ctx[-1][0] if ctx else ""
        if c == "," and top_kind in ("var_name", "env_name"):
            raw_name = s[ctx[-1][1]:i]
            if top_kind == "var_name":
                if _css_is_valid_custom_prop_name(raw_name) is None:
                    return False
            else:
                t = _trim_svg_ws(raw_name)
                pi = _css_parse_ident_at(t, 0)
                if pi is None or pi[1] != len(t):
                    return False
            ctx[-1] = ("fb", i)
            i += 1
            continue
        if c in ("'", '"'):
            q = c
            j = i + 1
            while j < n:
                ch = s[j]
                if ch == "\\":
                    j = _skip_css_escape(s, j)
                elif ch == q:
                    j += 1
                    break
                elif ch in ("\n", "\r", "\x0c"):
                    return False
                else:
                    j += 1
            i = j
            continue
        if c == "<" and s[i:i + 4] == "<!--":
            i += 4
            continue
        ident = _css_ident_func_at(s, i, n)
        if ident is not None:
            fn, j = ident
            if fn == "url":
                u_end = _css_scan_unquoted_url(s, j)
                if u_end is not None:
                    if u_end < 0:
                        return False
                    i = u_end
                    continue
                i = j
                continue
            if fn in ("var", "env", "attr") and top_kind not in ("var_name", "env_name"):
                ctx.append((f"{fn}_name" if fn != "attr" else "attr", j + 1))
                i = j + 1
                continue
            i = j
            continue
        if c == "\\":
            i = _skip_css_escape(s, i)
        elif c in ("(", "[", "{"):
            ctx.append((c, i))
            i += 1
        elif c == ")":
            if not ctx or top_kind in ("[", "{"):
                return False
            _, st_idx = ctx.pop()
            if top_kind == "var_name":
                if _css_is_valid_custom_prop_name(s[st_idx:i]) is None:
                    return False
            elif top_kind == "env_name":
                t = _trim_svg_ws(s[st_idx:i])
                pi = _css_parse_ident_at(t, 0)
                if pi is None or pi[1] != len(t):
                    return False
            elif top_kind == "attr":
                if not _trim_svg_ws(s[st_idx:i]):
                    return False
            i += 1
        elif c == "]":
            if not ctx or top_kind != "[":
                return False
            ctx.pop()
            i += 1
        elif c == "}":
            if not ctx or top_kind != "{":
                return False
            ctx.pop()
            i += 1
        elif c in (";", "!") and (not ctx or top_kind == "fb"):
            return False
        else:
            if top_kind not in ("var_name", "env_name"):
                m = search(s, i + 1)
                if m is None:
                    break
                nxt = m.start()
                while nxt > i + 1 and _is_css_ident_char(s[nxt - 1]):
                    nxt -= 1
                i = nxt
            else:
                i += 1
    return not ctx


def _css_is_valid_property_syntax(syntax: str) -> bool:
    """Validate a `@property` `syntax` string per CSS Properties & Values API §2.2."""
    syn = _trim_svg_ws(syntax)
    if syn == "*":
        return True
    for alt_raw in syn.split("|"):
        alt = _trim_svg_ws(alt_raw)
        if not alt:
            return False
        if alt[-1] in ("+", "#"):
            base = alt[:-1]
            if base == "<transform-list>":
                return False
        else:
            base = alt
        if base.startswith("<") and base.endswith(">"):
            if base not in _CSS_PROPERTY_TYPES:
                return False
        else:
            pi = _css_parse_ident_at(base, 0)
            if pi is None or pi[1] != len(base):
                return False
            low = _ascii_lower(pi[0])
            if low in ("initial", "inherit", "unset", "revert", "revert-layer", "default"):
                return False
    return True


def _parse_css_number(raw: str) -> float | None:
    """Parse a CSS `<number>` literal or CSS Values 4 math expression (`calc()`, `min()`, etc.)."""
    s = _trim_svg_ws(raw)
    if not s:
        return None
    if _is_css_calc(s):
        return _eval_css_calc(
            s, mode="number", whole=0.0, font=16.0, root_font=16.0, root_vw=300.0, root_vh=150.0,
            allow_unitless=False, allow_pct=False, pct_as_number=False,
        )
    return _parse_svg_number_strict(s)


def _parse_css_percentage(raw: str) -> float | None:
    """Parse a CSS `<percentage>` literal or pure-percentage CSS math expression."""
    s = _trim_svg_ws(raw)
    if not s:
        return None
    if _is_css_calc(s):
        res = _eval_css_calc_color(s, pct_scale=100.0, allow_angle=False)
        return res[0] if (res is not None and res[1]) else None
    return _parse_svg_number_strict(s[:-1]) if s.endswith("%") else None


def _css_would_start_number(s: str, i: int) -> bool:
    """CSS Syntax 3 §4.3.3: whether `s[i:]` starts a `<number-token>`."""
    n = len(s)
    if i >= n:
        return False
    c = s[i]
    if "0" <= c <= "9":
        return True
    if c == ".":
        return i + 1 < n and "0" <= s[i + 1] <= "9"
    if c in ("+", "-"):
        if i + 1 < n and "0" <= s[i + 1] <= "9":
            return True
        return i + 2 < n and s[i + 1] == "." and "0" <= s[i + 2] <= "9"
    return False


def _css_scan_number_end(s: str, i: int) -> int:
    """Consume a CSS Syntax 3 §4.3.3 number starting at `s[i]`."""
    n = len(s)
    if i < n and s[i] in ("+", "-"):
        i += 1
    while i < n and "0" <= s[i] <= "9":
        i += 1
    if i + 1 < n and s[i] == "." and "0" <= s[i + 1] <= "9":
        i += 2
        while i < n and "0" <= s[i] <= "9":
            i += 1
    if i < n and s[i] in ("e", "E"):
        j = i + 1
        if j < n and s[j] in ("+", "-"):
            j += 1
        if j < n and "0" <= s[j] <= "9":
            i = j + 1
            while i < n and "0" <= s[i] <= "9":
                i += 1
    return i


def _css_scan_bracket_block_end(s: str, open_idx: int, open_ch: str, close_ch: str) -> int:
    """Return index past matching `close_ch` for `s[open_idx] == open_ch`, or `len(s)`."""
    n = len(s)
    depth = 1
    i = open_idx + 1
    while i < n:
        c = s[i]
        if c == "\\":
            i = _skip_css_escape(s, i)
        elif c in ("'", '"'):
            i = _css_string_end(s, i)
        elif c == open_ch:
            depth += 1
            i += 1
        elif c == close_ch:
            depth -= 1
            i += 1
            if depth == 0:
                return i
        else:
            i += 1
    return n


def _split_css_top_level_ws(s: str) -> list[str]:
    """Split `s` into top-level CSS Syntax 3 component-value slices, skipping CSS
    whitespace and `\\x01` comment token-boundary markers."""
    out: list[str] = []
    n = len(s)
    i = 0
    while i < n:
        while i < n and s[i] in _CSS_TOK_SEP:
            i += 1
        if i >= n:
            break
        start = i
        ch = s[i]
        if ch in ("'", '"'):
            i = _css_string_end(s, i)
            out.append(s[start:i])
            continue
        if ch == "#":
            j = i + 1
            while j < n:
                c = s[j]
                if c == "\\":
                    dec = _css_decode_escape(s, j)
                    if dec is None:
                        break
                    j = dec[1]
                elif _is_css_ident_char(c):
                    j += 1
                else:
                    break
            out.append(s[start:j])
            i = j
            continue
        if _css_would_start_number(s, i):
            j = _css_scan_number_end(s, i)
            if j < n and s[j] == "%":
                j += 1
            elif j < n:
                ident = _css_parse_ident_at(s, j)
                if ident is not None:
                    j = ident[1]
            out.append(s[start:j])
            i = j
            continue
        ident = _css_parse_ident_at(s, i)
        if ident is not None:
            name, end = ident
            if end < n and s[end] == "(":
                if _ascii_lower(name) == "url":
                    u_end = _css_unquoted_url_end(s, start)
                    if u_end is not None:
                        out.append(s[start:u_end])
                        i = u_end
                        continue
                close = _find_css_matching_paren(s, end)
                tok_end = (close + 1) if close >= 0 else n
                out.append(s[start:tok_end])
                i = tok_end
                continue
            out.append(s[start:end])
            i = end
            continue
        if ch == "(":
            close = _find_css_matching_paren(s, i)
            tok_end = (close + 1) if close >= 0 else n
            out.append(s[start:tok_end])
            i = tok_end
            continue
        if ch == "[":
            tok_end = _css_scan_bracket_block_end(s, i, "[", "]")
            out.append(s[start:tok_end])
            i = tok_end
            continue
        if ch == "{":
            tok_end = _css_scan_bracket_block_end(s, i, "{", "}")
            out.append(s[start:tok_end])
            i = tok_end
            continue
        out.append(s[start:i + 1])
        i += 1
    return out


def _css_canonicalize_int(s: str) -> str | None:
    """If `s` is a CSS math expression evaluating to a number, round half toward +inf
    and clamp to the signed 32-bit `<integer>` range."""
    if not _is_css_calc(s):
        return None
    v = _parse_css_number(s)
    if v is None or not math.isfinite(v):
        return None
    r = math.floor(v + 0.5)
    if r > 2147483647.0:
        return "2147483647"
    if r < -2147483648.0:
        return "-2147483648"
    return str(int(r))


def _css_canonicalize_int_for_alt(s: str, matched_alt: str) -> str | None:
    if matched_alt == "<integer>":
        return _css_canonicalize_int(s)
    if matched_alt == "<integer>+":
        parts = _split_css_top_level_ws(s)
        changed = False
        out: list[str] = []
        for p in parts:
            ci = _css_canonicalize_int(p)
            if ci is not None:
                out.append(ci)
                changed = True
            else:
                out.append(p)
        return " ".join(out) if changed else None
    if matched_alt == "<integer>#":
        parts = _split_css_selector_list(s)
        changed = False
        out = []
        for p in parts:
            tp = _trim_svg_ws(p)
            ci = _css_canonicalize_int(tp)
            if ci is not None:
                out.append(ci)
                changed = True
            else:
                out.append(tp)
        return ", ".join(out) if changed else None
    return None


def _css_property_atom_matches(item: str, comp: str, initial: bool = False) -> bool:
    s = _trim_svg_ws(item)
    if not s or _css_wide_keyword(s) is not None:
        return False
    low = _ascii_lower(s)
    if comp == "<color>":
        return _is_valid_color_value(s)
    if comp in ("<length>", "<length-percentage>"):
        if initial and _css_has_relative_length_unit(s):
            return False
        if comp == "<length>" and "%" in s:
            return False
        if not _is_css_calc(s):
            parsed = _split_css_number_and_unit(s)
            if parsed is None or (parsed[1] == "" and parsed[0] != 0.0):
                return False
        return _is_valid_css_geometry_length(s, False, False)
    if comp == "<percentage>":
        return _parse_css_percentage(s) is not None
    if comp == "<number>":
        return _parse_css_number(s) is not None
    if comp == "<integer>":
        if _is_css_calc(s):
            return _parse_css_number(s) is not None
        t = s[1:] if s[:1] in ("+", "-") else s
        return bool(t) and all("0" <= ch <= "9" for ch in t)
    if comp == "<angle>":
        if not _is_css_calc(s):
            parsed = _split_css_number_and_unit(s)
            if parsed is None or parsed[1] == "":
                return False
        return _parse_css_angle_deg(s) is not None
    if comp == "<url>":
        return _ascii_lower(s[:4]) == "url(" and _find_css_matching_paren(s, 3) == len(s) - 1
    if comp == "<transform-list>":
        return low != "none" and _is_valid_css_transform(s)
    if comp == "<transform-function>":
        if not _is_valid_css_transform(s):
            return False
        return _find_css_matching_paren(s, s.find("(")) == len(s) - 1
    if comp == "<custom-ident>":
        pi = _css_parse_ident_at(s, 0)
        return pi is not None and pi[1] == len(s) and low != "default"
    return s == comp


def _css_property_matching_alt(val: str, syntax: str, initial: bool = False) -> str | None:
    syn = _trim_svg_ws(syntax)
    if not syn:
        return None
    if syn == "*":
        return "*"
    s = _trim_svg_ws(val)
    if not s:
        return None
    for alt_raw in syn.split("|"):
        alt = _trim_svg_ws(alt_raw)
        if not alt:
            continue
        if alt.endswith("+"):
            parts = _split_css_top_level_ws(s)
            if parts and all(_css_property_atom_matches(p, alt[:-1], initial) for p in parts):
                return alt
        elif alt.endswith("#"):
            parts = _split_css_selector_list(s)
            if parts and all(_css_property_atom_matches(p, alt[:-1], initial) for p in parts):
                return alt
        elif _css_property_atom_matches(s, alt, initial):
            return alt
    return None


def _css_property_value_matches_syntax(val: str, syntax: str, initial: bool = False) -> bool:
    return _css_property_matching_alt(val, syntax, initial=initial) is not None


def _parse_css_property_rule_body(prelude: str, body: str) -> tuple[str, str, bool, str | None] | None:
    """Parse `@property <prelude> { <body> }` -> `(prop_name, syntax, inherits, initial_value)` or `None`."""
    prop_name = _css_is_valid_custom_prop_name(prelude)
    if prop_name is None:
        return None
    syntax: str | None = None
    inherits: bool | None = None
    initial_value: str | None = None
    for item in _split_css_declarations(body):
        colon = item.find(":")
        if colon < 0:
            continue
        dname = _css_unescape_prop_name(item[:colon])
        dval, imp = _strip_top_level_important(_trim_svg_ws(item[colon + 1:]))
        if imp:
            continue
        if dname == "syntax":
            ps = _css_parse_string_at(dval, 0)
            if ps is not None and ps[1] == len(dval) and _css_is_valid_property_syntax(_trim_svg_ws(ps[0])):
                syntax = _trim_svg_ws(ps[0])
        elif dname == "inherits":
            dl = _ascii_lower(dval)
            if dl == "true":
                inherits = True
            elif dl == "false":
                inherits = False
        elif dname == "initial-value":
            # A value that breaks the grammar is no declaration, so an earlier one stands;
            # a good one that holds a `var()` stands and undoes the rule.
            if _css_validate_var_syntax(dval):
                initial_value = dval
    if syntax is None or inherits is None:
        return None
    if initial_value is not None and (_css_has_var(initial_value) or _css_wide_keyword(initial_value) is not None):
        return None
    if syntax != "*":
        if initial_value is None:
            return None
        matched_alt = _css_property_matching_alt(initial_value, syntax, initial=True)
        if matched_alt is None:
            return None
        ci = _css_canonicalize_int_for_alt(_trim_svg_ws(initial_value), matched_alt)
        if ci is not None:
            initial_value = ci
    return (prop_name, syntax, inherits, initial_value)


def _css_substitute_vars(
    raw: str,
    lookup,
    depth: int = 0,
    budget: list[int] | None = None,
) -> str | None:
    """Substitute all `var(...)`/`env(...)`/`attr(...)` occurrences in `raw` via `lookup(name) -> str | None`."""
    if depth > 64:
        return None
    if budget is None:
        budget = [_CSS_VAR_MAX_BYTES]
    out: list[str] = []
    last_char = ""

    def append_piece(piece: str) -> bool:
        nonlocal last_char
        if not piece:
            return True
        if last_char and _css_token_glue_char(last_char) and _css_token_glue_char(piece[0]):
            budget[0] -= 1
            out.append(" ")
        budget[0] -= len(piece.encode("utf-8"))
        if budget[0] < 0:
            return False
        out.append(piece)
        last_char = piece[-1]
        return True

    pos = 0
    n = len(raw)
    while pos < n:
        hit = _css_find_subst_open(raw, pos, n)
        if hit is None:
            if not append_piece(raw[pos:]):
                return None
            break
        v_idx, lparen, kind = hit
        if v_idx > pos and not append_piece(raw[pos:v_idx]):
            return None
        close_p = _find_css_matching_paren(raw, lparen)
        if kind == "attr":
            return None
        inner = raw[lparen + 1:close_p]
        raw_name, fallback = _css_split_var_args(inner)
        if kind == "env":
            val = None
        else:
            cname = _css_is_valid_custom_prop_name(raw_name)
            if cname is None:
                return None
            val = lookup(cname)
        if val is None:
            if fallback is None:
                return None
            val = _css_substitute_vars(fallback, lookup, depth + 1, budget)
            if val is None:
                return None
        if not append_piece(val):
            return None
        pos = close_p + 1
    return "".join(out)


_TRI_TRUE = 1
_TRI_FALSE = 0
_TRI_UNKNOWN = -1


def _tri_not(v: int) -> int:
    if v == _TRI_TRUE:
        return _TRI_FALSE
    if v == _TRI_FALSE:
        return _TRI_TRUE
    return _TRI_UNKNOWN


def _tri_and(a: int, b: int) -> int:
    if a == _TRI_FALSE or b == _TRI_FALSE:
        return _TRI_FALSE
    if a == _TRI_TRUE and b == _TRI_TRUE:
        return _TRI_TRUE
    return _TRI_UNKNOWN


def _tri_or(a: int, b: int) -> int:
    if a == _TRI_TRUE or b == _TRI_TRUE:
        return _TRI_TRUE
    if a == _TRI_FALSE and b == _TRI_FALSE:
        return _TRI_FALSE
    return _TRI_UNKNOWN


def _split_css_top_level(s: str, sep: str) -> list[str]:
    out: list[str] = []
    start = 0
    i = 0
    n = len(s)
    paren = 0
    bracket = 0
    while i < n:
        c = s[i]
        if c == "\\":
            i = _skip_css_escape(s, i)
        elif c in ("'", '"'):
            i = _css_string_end(s, i)
        elif c == "(":
            paren += 1
            i += 1
        elif c == ")":
            if paren > 0:
                paren -= 1
            i += 1
        elif c == "[":
            bracket += 1
            i += 1
        elif c == "]":
            if bracket > 0:
                bracket -= 1
            i += 1
        elif c == sep and paren == 0 and bracket == 0:
            out.append(s[start:i])
            start = i + 1
            i += 1
        else:
            i += 1
    out.append(s[start:])
    return out


def _css_media_parse_length(raw: str, root_vw: float, root_vh: float) -> float | None:
    s = _trim_css_tok_sep(raw)
    if not s:
        return None
    bare = _parse_svg_number_strict(s)
    if bare is not None:
        return 0.0 if bare == 0.0 else None
    if "%" in s:
        return None
    return _flatten_svg_length_px(s, math.nan, 16.0, 16.0, root_vw, root_vh, clamp_non_neg=False)


def _css_media_parse_ratio(raw: str) -> float | None:
    s = _trim_css_tok_sep(raw)
    if not s:
        return None
    parts = _split_css_top_level(s, "/")
    if len(parts) == 1:
        v = _parse_svg_number_strict(_trim_css_tok_sep(parts[0]))
        return v if (v is not None and v >= 0.0) else None
    if len(parts) == 2:
        a = _parse_svg_number_strict(_trim_css_tok_sep(parts[0]))
        b = _parse_svg_number_strict(_trim_css_tok_sep(parts[1]))
        if a is None or b is None or a < 0.0 or b < 0.0:
            return None
        if b == 0.0:
            return math.inf if a > 0.0 else None
        return a / b
    return None


def _css_media_parse_resolution_dpi(raw: str) -> float | None:
    s = _ascii_lower(_trim_css_tok_sep(raw))
    if not s:
        return None
    for unit, scale in (("dppx", 96.0), ("dpcm", 2.54), ("dpi", 1.0), ("x", 96.0)):
        if s.endswith(unit):
            num = _parse_svg_number_strict(s[:-len(unit)])
            if num is not None and num >= 0.0:
                return num * scale
            return None
    return None


def _css_media_parse_int(raw: str) -> float | None:
    s = _trim_css_tok_sep(raw)
    if not s:
        return None
    sign = 1.0
    if s[0] in ("+", "-"):
        if s[0] == "-":
            sign = -1.0
        s = s[1:]
    if not s or not all("0" <= c <= "9" for c in s):
        return None
    return sign * float(int(s))


def _css_media_parse_bool_int(raw: str) -> float | None:
    v = _css_media_parse_int(raw)
    if v is None:
        return None
    if v == 0.0:
        return 0.0
    if v == 1.0:
        return 1.0
    return None


def _css_media_parse_nonneg_num(raw: str) -> float | None:
    v = _parse_svg_number_strict(_trim_css_tok_sep(raw))
    return v if (v is not None and v >= 0.0) else None


def _css_media_compare(lhs: float, op: str, rhs: float) -> bool:
    if math.isinf(lhs) or math.isinf(rhs):
        if op == "=":
            return lhs == rhs
        if op == "<":
            return lhs < rhs
        if op == "<=":
            return lhs <= rhs
        if op == ">":
            return lhs > rhs
        if op == ">=":
            return lhs >= rhs
        return False
    eps = 1e-9
    if op == "=":
        return abs(lhs - rhs) <= eps
    if op == "<":
        return lhs < rhs - eps
    if op == "<=":
        return lhs <= rhs + eps
    if op == ">":
        return lhs > rhs + eps
    if op == ">=":
        return lhs >= rhs - eps
    return False


def _css_media_feature_value(fname: str, root_vw: float, root_vh: float) -> tuple[float, str] | None:
    if fname in ("width", "device-width"):
        return (root_vw, "len")
    if fname in ("height", "device-height"):
        return (root_vh, "len")
    if fname in ("aspect-ratio", "device-aspect-ratio"):
        return ((root_vw / root_vh) if root_vh > 0.0 else math.inf, "ratio")
    if fname == "resolution":
        return (96.0, "res")
    if fname == "color":
        return (8.0, "int")
    if fname in ("monochrome", "color-index"):
        return (0.0, "int")
    if fname in ("horizontal-viewport-segments", "vertical-viewport-segments"):
        return (1.0, "int")
    return None


def _css_media_parse_feat_rhs(kind: str, raw: str, root_vw: float, root_vh: float) -> float | None:
    if kind == "len":
        return _css_media_parse_length(raw, root_vw, root_vh)
    if kind == "ratio":
        return _css_media_parse_ratio(raw)
    if kind == "res":
        return _css_media_parse_resolution_dpi(raw)
    if kind == "int":
        return _css_media_parse_int(raw)
    if kind == "num":
        return _css_media_parse_nonneg_num(raw)
    return None


_CSS_MEDIA_DISCRETE_FEATURES: dict[str, tuple[str, frozenset[str]]] = {
    "prefers-color-scheme": ("light", frozenset({"light", "dark"})),
    "prefers-reduced-motion": ("no-preference", frozenset({"no-preference", "reduce"})),
    "prefers-contrast": ("no-preference", frozenset({"no-preference", "more", "less", "custom"})),
    "prefers-reduced-transparency": ("no-preference", frozenset({"no-preference", "reduce"})),
    "forced-colors": ("none", frozenset({"none", "active"})),
    "color-gamut": ("srgb", frozenset({"srgb", "p3", "rec2020"})),
    "dynamic-range": ("standard", frozenset({"standard", "high"})),
    "scripting": ("enabled", frozenset({"enabled", "none", "initial-only"})),
    "update": ("fast", frozenset({"fast", "none", "slow"})),
    "overflow-block": ("scroll", frozenset({"scroll", "none", "paged", "optional-paged"})),
    "overflow-inline": ("scroll", frozenset({"scroll", "none"})),
    "display-mode": (
        "browser",
        frozenset({"browser", "fullscreen", "standalone", "minimal-ui", "window-controls-overlay", "picture-in-picture"}),
    ),
    "device-posture": ("continuous", frozenset({"continuous", "folded"})),
}
_CSS_MEDIA_BOOL_TRUE_FEATURES: frozenset[str] = frozenset({
    "orientation", "resolution", "prefers-color-scheme",
    "color", "-webkit-device-pixel-ratio", "-webkit-transform-3d",
    "color-gamut", "dynamic-range", "scripting", "update",
    "overflow-block", "overflow-inline", "display-mode",
    "horizontal-viewport-segments", "vertical-viewport-segments", "device-posture",
})
_CSS_MEDIA_BOOL_FALSE_FEATURES: frozenset[str] = frozenset({
    "monochrome", "prefers-reduced-motion", "color-index", "grid",
    "prefers-contrast", "prefers-reduced-transparency", "forced-colors",
})


def _css_media_eval_feature(inner: str, root_vw: float, root_vh: float) -> int:
    s = _trim_css_tok_sep(inner)
    if not s:
        return _TRI_FALSE
    # 1. Plain `name : value`
    colon = -1
    i = 0
    n = len(s)
    paren = 0
    while i < n:
        c = s[i]
        if c == "\\":
            i = _skip_css_escape(s, i)
        elif c in ("'", '"'):
            i = _css_string_end(s, i)
        elif c == "(":
            paren += 1
            i += 1
        elif c == ")":
            if paren > 0:
                paren -= 1
            i += 1
        elif c == ":" and paren == 0:
            colon = i
            break
        else:
            i += 1
    if colon >= 0:
        raw_name = _trim_css_tok_sep(s[:colon])
        raw_val = _trim_css_tok_sep(s[colon + 1:])
        pi = _css_parse_ident_at(raw_name, 0)
        if pi is None or pi[1] != len(raw_name) or not raw_val:
            return _TRI_FALSE
        fname = _ascii_lower(pi[0])
        if fname in ("-webkit-device-pixel-ratio", "-webkit-min-device-pixel-ratio", "-webkit-max-device-pixel-ratio"):
            op = ">=" if fname == "-webkit-min-device-pixel-ratio" else ("<=" if fname == "-webkit-max-device-pixel-ratio" else "=")
            rhs = _css_media_parse_nonneg_num(raw_val)
            if rhs is None:
                return _TRI_FALSE
            return _TRI_TRUE if _css_media_compare(1.0, op, rhs) else _TRI_FALSE
        op = "="
        base = fname
        if fname.startswith("min-"):
            op = ">="
            base = fname[4:]
        elif fname.startswith("max-"):
            op = "<="
            base = fname[4:]
        fv = _css_media_feature_value(base, root_vw, root_vh)
        if fv is not None:
            actual, kind = fv
            rhs = _css_media_parse_feat_rhs(kind, raw_val, root_vw, root_vh)
            if rhs is None:
                return _TRI_FALSE
            return _TRI_TRUE if _css_media_compare(actual, op, rhs) else _TRI_FALSE
        if op != "=":
            return _TRI_UNKNOWN
        if fname == "grid":
            bv = _css_media_parse_bool_int(raw_val)
            return _TRI_TRUE if bv == 0.0 else _TRI_FALSE
        if fname == "-webkit-transform-3d":
            bv = _css_media_parse_bool_int(raw_val)
            return _TRI_TRUE if bv == 1.0 else _TRI_FALSE
        vlow = _ascii_lower(raw_val)
        if fname == "orientation":
            if vlow == "portrait":
                return _TRI_TRUE if root_vh >= root_vw else _TRI_FALSE
            if vlow == "landscape":
                return _TRI_TRUE if root_vw > root_vh else _TRI_FALSE
            return _TRI_FALSE
        disc = _CSS_MEDIA_DISCRETE_FEATURES.get(fname)
        if disc is not None:
            want, _ = disc
            return _TRI_TRUE if vlow == want else _TRI_FALSE
        return _TRI_UNKNOWN

    # 2. Range `a op b` or `a op1 b op2 c`
    ops: list[tuple[int, int, str]] = []
    i = 0
    paren = 0
    while i < n:
        c = s[i]
        if c == "\\":
            i = _skip_css_escape(s, i)
        elif c in ("'", '"'):
            i = _css_string_end(s, i)
        elif c == "(":
            paren += 1
            i += 1
        elif c == ")":
            if paren > 0:
                paren -= 1
            i += 1
        elif paren == 0 and c in ("<", ">", "="):
            if c in ("<", ">") and i + 1 < n and s[i + 1] == "=":
                ops.append((i, i + 2, s[i:i + 2]))
                i += 2
            else:
                ops.append((i, i + 1, c))
                i += 1
        else:
            i += 1
    if ops:
        if len(ops) == 1:
            o0, o1, op = ops[0]
            lhs_s = _trim_css_tok_sep(s[:o0])
            rhs_s = _trim_css_tok_sep(s[o1:])
            if not lhs_s or not rhs_s:
                return _TRI_FALSE
            pl = _css_parse_ident_at(lhs_s, 0)
            pr = _css_parse_ident_at(rhs_s, 0)
            if pl is not None and pl[1] == len(lhs_s):
                fname = _ascii_lower(pl[0])
                fv = _css_media_feature_value(fname, root_vw, root_vh)
                if fv is None:
                    return _TRI_UNKNOWN
                actual, kind = fv
                rhs = _css_media_parse_feat_rhs(kind, rhs_s, root_vw, root_vh)
                if rhs is None:
                    return _TRI_FALSE
                return _TRI_TRUE if _css_media_compare(actual, op, rhs) else _TRI_FALSE
            if pr is not None and pr[1] == len(rhs_s):
                fname = _ascii_lower(pr[0])
                fv = _css_media_feature_value(fname, root_vw, root_vh)
                if fv is None:
                    return _TRI_UNKNOWN
                actual, kind = fv
                lhs = _css_media_parse_feat_rhs(kind, lhs_s, root_vw, root_vh)
                if lhs is None:
                    return _TRI_FALSE
                return _TRI_TRUE if _css_media_compare(lhs, op, actual) else _TRI_FALSE
            return _TRI_FALSE
        if len(ops) == 2:
            (a0, a1, op1), (b0, b1, op2) = ops
            if not ((op1 in ("<", "<=") and op2 in ("<", "<=")) or (op1 in (">", ">=") and op2 in (">", ">="))):
                return _TRI_FALSE
            v1_s = _trim_css_tok_sep(s[:a0])
            mid_s = _trim_css_tok_sep(s[a1:b0])
            v2_s = _trim_css_tok_sep(s[b1:])
            pm = _css_parse_ident_at(mid_s, 0)
            if pm is None or pm[1] != len(mid_s):
                return _TRI_FALSE
            fname = _ascii_lower(pm[0])
            fv = _css_media_feature_value(fname, root_vw, root_vh)
            if fv is None:
                return _TRI_UNKNOWN
            actual, kind = fv
            v1 = _css_media_parse_feat_rhs(kind, v1_s, root_vw, root_vh)
            v2 = _css_media_parse_feat_rhs(kind, v2_s, root_vw, root_vh)
            if v1 is None or v2 is None:
                return _TRI_FALSE
            return _TRI_TRUE if (_css_media_compare(v1, op1, actual) and _css_media_compare(actual, op2, v2)) else _TRI_FALSE
        return _TRI_FALSE

    # 3. Boolean feature
    pi = _css_parse_ident_at(s, 0)
    if pi is None or pi[1] != len(s):
        return _TRI_FALSE
    fname = _ascii_lower(pi[0])
    if fname in ("width", "device-width"):
        return _TRI_TRUE if root_vw > 0.0 else _TRI_FALSE
    if fname in ("height", "device-height"):
        return _TRI_TRUE if root_vh > 0.0 else _TRI_FALSE
    if fname in ("aspect-ratio", "device-aspect-ratio"):
        return _TRI_TRUE if (root_vw > 0.0 and root_vh > 0.0) else _TRI_FALSE
    if fname in _CSS_MEDIA_BOOL_TRUE_FEATURES:
        return _TRI_TRUE
    if fname in _CSS_MEDIA_BOOL_FALSE_FEATURES:
        return _TRI_FALSE
    return _TRI_UNKNOWN


def _css_has_top_level_logic_kw(s: str) -> bool:
    i = 0
    n = len(s)
    paren = 0
    while i < n:
        c = s[i]
        if c == "\\":
            i = _skip_css_escape(s, i)
        elif c in ("'", '"'):
            i = _css_string_end(s, i)
        elif c == "(":
            paren += 1
            i += 1
        elif c == ")":
            if paren > 0:
                paren -= 1
            i += 1
        elif paren == 0 and c not in _CSS_TOK_SEP:
            pi = _css_parse_ident_at(s, i)
            if pi is not None:
                kw = _ascii_lower(pi[0])
                if kw in ("and", "or"):
                    before_ok = (i == 0 or s[i - 1] in _CSS_TOK_SEP or s[i - 1] == ")")
                    after_ok = (pi[1] < n and s[pi[1]] in _CSS_TOK_SEP)
                    if before_ok and after_ok:
                        return True
                i = pi[1]
            else:
                i += 1
        else:
            i += 1
    return False


def _css_media_eval_in_parens(s: str, open_idx: int, root_vw: float, root_vh: float, depth: int) -> tuple[int, int] | None:
    n = len(s)
    if open_idx >= n:
        return None
    if s[open_idx] == "(":
        close_idx = _find_css_matching_paren(s, open_idx)
        if close_idx < 0:
            return None
        inner = _trim_css_tok_sep(s[open_idx + 1:close_idx])
        if not inner:
            return (_TRI_FALSE, close_idx + 1)
        is_cond = inner[0] == "(" or _css_has_top_level_logic_kw(inner)
        if not is_cond:
            pi = _css_parse_ident_at(inner, 0)
            if pi is not None and pi[1] < len(inner):
                if _ascii_lower(pi[0]) == "not" and inner[pi[1]] in _CSS_TOK_SEP:
                    is_cond = True
                elif inner[pi[1]] == "(":
                    is_cond = True
        if is_cond:
            val = _css_media_eval_condition(inner, root_vw, root_vh, True, depth + 1)
        else:
            val = _css_media_eval_feature(inner, root_vw, root_vh)
        return (val, close_idx + 1)
    # `<general-enclosed>` function token `ident(...)` -> Kleene unknown
    pi = _css_parse_ident_at(s, open_idx)
    if pi is not None and pi[1] < n and s[pi[1]] == "(":
        close_idx = _find_css_matching_paren(s, pi[1])
        if close_idx < 0:
            return None
        return (_TRI_UNKNOWN, close_idx + 1)
    return None


def _css_media_eval_condition(s: str, root_vw: float, root_vh: float, allow_or: bool, depth: int = 0) -> int:
    if depth > 32:
        return _TRI_FALSE
    t = _trim_css_tok_sep(s)
    if not t:
        return _TRI_FALSE
    n = len(t)
    # `not <media-in-parens>` (requires whitespace/comment after `not`; `not(` is a function token)
    pi = _css_parse_ident_at(t, 0)
    if pi is not None and _ascii_lower(pi[0]) == "not" and pi[1] < n and t[pi[1]] in _CSS_TOK_SEP:
        j = pi[1]
        while j < n and t[j] in _CSS_TOK_SEP:
            j += 1
        res = _css_media_eval_in_parens(t, j, root_vw, root_vh, depth)
        if res is None:
            return _TRI_FALSE
        val, nxt = res
        if _trim_css_tok_sep(t[nxt:]):
            return _TRI_FALSE
        return _tri_not(val)
    res = _css_media_eval_in_parens(t, 0, root_vw, root_vh, depth)
    if res is None:
        return _TRI_FALSE
    acc, pos = res
    op_kind: str | None = None
    while True:
        while pos < n and t[pos] in _CSS_TOK_SEP:
            pos += 1
        if pos >= n:
            return acc
        kw_p = _css_parse_ident_at(t, pos)
        if kw_p is None:
            return _TRI_FALSE
        kw = _ascii_lower(kw_p[0])
        if kw not in ("and", "or"):
            return _TRI_FALSE
        if kw == "or" and not allow_or:
            return _TRI_FALSE
        if op_kind is not None and op_kind != kw:
            return _TRI_FALSE
        op_kind = kw
        pos = kw_p[1]
        if pos >= n or t[pos] not in _CSS_TOK_SEP:
            return _TRI_FALSE
        while pos < n and t[pos] in _CSS_TOK_SEP:
            pos += 1
        res2 = _css_media_eval_in_parens(t, pos, root_vw, root_vh, depth)
        if res2 is None:
            return _TRI_FALSE
        v2, pos = res2
        acc = _tri_and(acc, v2) if kw == "and" else _tri_or(acc, v2)


def _css_media_eval_single_query(q: str, root_vw: float, root_vh: float) -> int:
    t = _trim_css_tok_sep(q)
    if not t:
        return _TRI_FALSE
    n = len(t)
    if t[0] == "(":
        return _css_media_eval_condition(t, root_vw, root_vh, True, 0)
    p1 = _css_parse_ident_at(t, 0)
    if p1 is None:
        return _TRI_FALSE
    if p1[1] < n and t[p1[1]] == "(":
        return _css_media_eval_condition(t, root_vw, root_vh, True, 0)
    w1 = _ascii_lower(p1[0])
    pos = p1[1]
    modifier = ""
    if w1 == "not":
        j = pos
        while j < n and t[j] in _CSS_TOK_SEP:
            j += 1
        if j == pos or j >= n:
            return _TRI_FALSE
        if t[j] == "(":
            return _css_media_eval_condition(t, root_vw, root_vh, True, 0)
        p2 = _css_parse_ident_at(t, j)
        if p2 is None:
            return _TRI_FALSE
        if p2[1] < n and t[p2[1]] == "(":
            return _css_media_eval_condition(t, root_vw, root_vh, True, 0)
        modifier = "not"
        mtype = _ascii_lower(p2[0])
        pos = p2[1]
    elif w1 == "only":
        j = pos
        while j < n and t[j] in _CSS_TOK_SEP:
            j += 1
        if j == pos or j >= n:
            return _TRI_FALSE
        modifier = "only"
        p2 = _css_parse_ident_at(t, j)
        if p2 is None:
            return _TRI_FALSE
        mtype = _ascii_lower(p2[0])
        pos = p2[1]
    else:
        mtype = w1
    if mtype in ("only", "not", "and", "or", "layer"):
        return _TRI_FALSE
    res = _TRI_TRUE if mtype in ("all", "screen") else _TRI_FALSE
    sep_start = pos
    while pos < n and t[pos] in _CSS_TOK_SEP:
        pos += 1
    if pos < n:
        if pos == sep_start:
            return _TRI_FALSE
        p_and = _css_parse_ident_at(t, pos)
        if p_and is None or _ascii_lower(p_and[0]) != "and":
            return _TRI_FALSE
        j = p_and[1]
        if j >= n or t[j] not in _CSS_TOK_SEP:
            return _TRI_FALSE
        while j < n and t[j] in _CSS_TOK_SEP:
            j += 1
        if j >= n:
            return _TRI_FALSE
        cond = _css_media_eval_condition(t[j:], root_vw, root_vh, False, 0)
        res = _tri_and(res, cond)
    if modifier == "not":
        return _tri_not(res)
    return res


def _eval_css_media_query_list(text: str, root_vw: float, root_vh: float) -> bool:
    s = _trim_css_tok_sep(_css_close_open_eof(_strip_css_comments(text)))
    if not s:
        return True
    for arm in _split_css_top_level(s, ","):
        if _css_media_eval_single_query(arm, root_vw, root_vh) == _TRI_TRUE:
            return True
    return False


_CSS_SUPPORTS_UNIT_REQUIRED_LENGTH_PROPS: frozenset[str] = frozenset({
    "width", "height", "font-size", "letter-spacing", "word-spacing",
})
_CSS_SUPPORTS_EXTRA_PROPERTIES: frozenset[str] = frozenset({
    "margin", "margin-top", "margin-right", "margin-bottom", "margin-left",
    "padding", "padding-top", "padding-right", "padding-bottom", "padding-left",
    "border", "border-width", "border-style", "border-color", "border-radius",
    "background", "background-color", "background-image", "background-position", "background-size",
    "position", "top", "right", "bottom", "left", "inset", "z-index",
    "gap", "row-gap", "column-gap", "grid", "grid-template-columns", "grid-template-rows",
    "flex", "flex-direction", "flex-wrap", "align-items", "justify-content",
    "overflow", "overflow-x", "overflow-y", "box-sizing", "box-shadow", "outline",
    "animation", "animation-name", "animation-duration", "transition",
    "font", "line-height", "text-align", "white-space", "cursor", "pointer-events", "user-select",
    "vector-effect", "shape-rendering", "text-rendering", "image-rendering",
    "color-interpolation", "color-interpolation-filters",
    "mask", "clip-path", "filter", "backdrop-filter", "isolation", "will-change", "contain",
    "aspect-ratio", "container", "container-type", "container-name", "content",
    "appearance", "accent-color", "color-scheme",
    "-webkit-transform", "-webkit-filter", "-webkit-clip-path", "-webkit-mask", "-webkit-appearance",
})
_CSS_SUPPORTS_FONT_TECHS: frozenset[str] = frozenset({
    "features-opentype", "features-aat", "features-graphite",
    "color-colrv0", "color-colrv1", "color-svg", "color-sbix", "color-cbdt",
    "variations", "palettes", "incremental",
})
_CSS_SUPPORTS_FONT_FORMATS: frozenset[str] = frozenset({
    "collection", "opentype", "truetype", "woff", "woff2",
})
_CSS_SUPPORTS_AT_RULES: frozenset[str] = frozenset({
    "media", "supports", "layer", "scope", "namespace", "keyframes", "-webkit-keyframes",
    "font-face", "page", "container", "property", "counter-style", "starting-style",
    "font-palette-values", "font-feature-values", "view-transition", "position-try",
    "import", "charset",
})


def _css_value_has_valid_var(val: str) -> bool:
    """Return True if `val` has balanced delimiters, no top-level `;`/`!`,
    and contains at least one syntactically valid `var(--name[, fallback])`."""
    if not _css_custom_prop_value_valid(val):
        return False
    n = len(val)
    i = 0
    found = False
    while i < n:
        c = val[i]
        if c == "\\":
            i = _skip_css_escape(val, i)
        elif c in ("'", '"'):
            i = _css_string_end(val, i)
        elif _ascii_lower(val[i:i + 4]) == "var(" and (i == 0 or not (_is_css_ident_char(val[i - 1]) or val[i - 1] == "\\")):
            close_p = _find_css_matching_paren(val, i + 3)
            if close_p < 0:
                return False
            inner = val[i + 4:close_p]
            j = 0
            m = len(inner)
            while j < m and inner[j] in _CSS_TOK_SEP:
                j += 1
            pi = _css_parse_ident_at(inner, j)
            if pi is None or not pi[0].startswith("--") or len(pi[0]) <= 2:
                return False
            j = pi[1]
            while j < m and inner[j] in _CSS_TOK_SEP:
                j += 1
            if j < m and inner[j] != ",":
                return False
            found = True
            i = close_p + 1
        else:
            i += 1
    return found


def _eval_css_supports_decl(inner: str) -> bool:
    colon = -1
    i = 0
    n = len(inner)
    paren = 0
    bracket = 0
    while i < n:
        c = inner[i]
        if c == "\\":
            i = _skip_css_escape(inner, i)
        elif c in ("'", '"'):
            i = _css_string_end(inner, i)
        elif c == "(":
            paren += 1
            i += 1
        elif c == ")":
            if paren > 0:
                paren -= 1
            i += 1
        elif c == "[":
            bracket += 1
            i += 1
        elif c == "]":
            if bracket > 0:
                bracket -= 1
            i += 1
        elif c == ":" and paren == 0 and bracket == 0:
            colon = i
            break
        else:
            i += 1
    if colon < 0:
        return False
    raw_prop = _trim_css_tok_sep(inner[:colon])
    if not raw_prop:
        return False
    pi = _css_parse_ident_at(raw_prop, 0)
    if pi is None or pi[1] != len(raw_prop):
        return False
    prop_ident = pi[0]
    raw_val = inner[colon + 1:]
    val, _ = _strip_top_level_important(_trim_css_tok_sep(raw_val))
    if prop_ident.startswith("--"):
        return len(prop_ident) > 2 and _css_custom_prop_value_valid(val)
    if not val:
        return False
    prop = _ascii_lower(prop_ident)
    vlow = _ascii_lower(val)
    if prop == "all":
        return vlow in _CSS_WIDE_KEYWORDS or vlow == "revert-layer" or _css_value_has_valid_var(val)
    is_known = (
        prop in _CSS_GEOMETRY_PROPERTIES
        or prop in _CSS_PRESENTATION_PROPERTIES
        or prop in _CSS_SUPPORTS_EXTRA_PROPERTIES
    )
    if not is_known:
        return False
    if vlow in _CSS_WIDE_KEYWORDS or vlow == "revert-layer":
        return True
    if _css_value_has_valid_var(val):
        return True
    if prop in _CSS_SUPPORTS_UNIT_REQUIRED_LENGTH_PROPS:
        bare = _parse_svg_number_strict(val)
        if bare is not None and bare != 0.0:
            return False
    if prop in _CSS_GEOMETRY_PROPERTIES:
        return _resolve_css_geometry_value(prop, val, None) is not None
    if prop in _CSS_SUPPORTS_EXTRA_PROPERTIES:
        if prop == "-webkit-transform":
            return _is_valid_css_transform(val)
        return _css_custom_prop_value_valid(val)
    if prop == "transform":
        return _is_valid_css_transform(val)
    if prop == "transform-origin":
        return _is_valid_css_transform_origin(val)
    if prop == "transform-box":
        return _is_valid_css_transform_box(val)
    if prop == "translate":
        return _is_valid_css_translate(val)
    if prop == "rotate":
        return _is_valid_css_rotate(val)
    if prop == "scale":
        return _is_valid_css_scale(val)
    return _normalize_css_presentation_value(prop, val, allow_css_wide=True, is_css=True) is not None


def _css_supports_eval_in_parens(s: str, pos: int, namespaces: dict[str, str], depth: int) -> tuple[bool, int] | None:
    n = len(s)
    if pos >= n:
        return None
    if s[pos] == "(":
        close_idx = _find_css_matching_paren(s, pos)
        if close_idx < 0:
            return None
        inner = _trim_css_tok_sep(s[pos + 1:close_idx])
        if not inner:
            return (False, close_idx + 1)
        is_cond = inner[0] == "(" or _css_has_top_level_logic_kw(inner)
        if not is_cond:
            pi = _css_parse_ident_at(inner, 0)
            if pi is not None and pi[1] < len(inner):
                kw = _ascii_lower(pi[0])
                if kw == "not" and inner[pi[1]] in _CSS_TOK_SEP:
                    is_cond = True
                elif inner[pi[1]] == "(":
                    is_cond = True
        if is_cond:
            val = _eval_css_supports_condition(inner, namespaces, depth + 1)
        else:
            val = _eval_css_supports_decl(inner)
        return (val, close_idx + 1)
    pi = _css_parse_ident_at(s, pos)
    if pi is not None and pi[1] < n and s[pi[1]] == "(":
        fn = _ascii_lower(pi[0])
        close_idx = _find_css_matching_paren(s, pi[1])
        if close_idx < 0:
            return None
        raw_arg = s[pi[1] + 1:close_idx]
        arg = _trim_css_tok_sep(raw_arg)
        if fn == "selector":
            ok = _parse_css_selector(raw_arg, namespaces, forgiving=False) is not None
            return (ok, close_idx + 1)
        if fn == "font-tech":
            return (_ascii_lower(arg) in _CSS_SUPPORTS_FONT_TECHS, close_idx + 1)
        if fn == "font-format":
            fmt = arg
            if fmt and fmt[0] in ("'", '"'):
                ps = _css_parse_string_at(fmt, 0)
                if ps is None or _trim_css_tok_sep(fmt[ps[1]:]):
                    return (False, close_idx + 1)
                fmt = ps[0]
            return (_ascii_lower(fmt) in _CSS_SUPPORTS_FONT_FORMATS, close_idx + 1)
        if fn == "at-rule":
            if arg.startswith("@"):
                ai = _css_parse_ident_at(arg, 1)
                if ai is not None and ai[1] == len(arg):
                    return (_ascii_lower(ai[0]) in _CSS_SUPPORTS_AT_RULES, close_idx + 1)
            return (False, close_idx + 1)
        # `<general-enclosed>` unknown function token -> evaluates to False (not syntax error).
        return (False, close_idx + 1)
    return None


def _eval_css_supports_condition(text: str, namespaces: dict[str, str], depth: int = 0) -> bool:
    if depth > 32:
        return False
    t = _trim_css_tok_sep(text)
    if not t:
        return False
    n = len(t)
    pi = _css_parse_ident_at(t, 0)
    if pi is not None and _ascii_lower(pi[0]) == "not" and pi[1] < n and t[pi[1]] in _CSS_TOK_SEP:
        j = pi[1]
        while j < n and t[j] in _CSS_TOK_SEP:
            j += 1
        res = _css_supports_eval_in_parens(t, j, namespaces, depth)
        if res is None:
            return False
        val, nxt = res
        if _trim_css_tok_sep(t[nxt:]):
            return False
        return not val
    res = _css_supports_eval_in_parens(t, 0, namespaces, depth)
    if res is None:
        return False
    acc, pos = res
    op_kind: str | None = None
    while True:
        while pos < n and t[pos] in _CSS_TOK_SEP:
            pos += 1
        if pos >= n:
            return acc
        kw_p = _css_parse_ident_at(t, pos)
        if kw_p is None:
            return False
        kw = _ascii_lower(kw_p[0])
        if kw not in ("and", "or"):
            return False
        if op_kind is not None and op_kind != kw:
            return False
        op_kind = kw
        pos = kw_p[1]
        if pos >= n or t[pos] not in _CSS_TOK_SEP:
            return False
        while pos < n and t[pos] in _CSS_TOK_SEP:
            pos += 1
        res2 = _css_supports_eval_in_parens(t, pos, namespaces, depth)
        if res2 is None:
            return False
        v2, pos = res2
        acc = (acc and v2) if kw == "and" else (acc or v2)


class _CssLayerTree:
    """Cascade layer registry shared across all `<style>` sheets in one document."""

    def __init__(self) -> None:
        self.children: list[list[int]] = [[]]
        self.named: list[dict[str, int]] = [{}]

    def ensure_path(self, parent_id: int, parts: list[str]) -> int:
        cur = parent_id
        for p in parts:
            nxt = self.named[cur].get(p)
            if nxt is None:
                nxt = len(self.children)
                self.children.append([])
                self.named.append({})
                self.children[cur].append(nxt)
                self.named[cur][p] = nxt
            cur = nxt
        return cur

    def new_anon(self, parent_id: int) -> int:
        nid = len(self.children)
        self.children.append([])
        self.named.append({})
        self.children[parent_id].append(nid)
        return nid

    def compute_ranks(self) -> list[int]:
        """Iterative post-order DFS: sublayers before parent, earlier before later, unlayered (0) highest."""
        ranks = [0] * len(self.children)
        next_rank = 0
        stack: list[tuple[int, bool]] = [(0, False)]
        while stack:
            node, expanded = stack.pop()
            if expanded:
                ranks[node] = next_rank
                next_rank += 1
            else:
                stack.append((node, True))
                for ch in reversed(self.children[node]):
                    stack.append((ch, False))
        return ranks


def _parse_css_layer_name(raw: str) -> list[str] | None:
    s = _trim_css_tok_sep(raw)
    if not s:
        return None
    parts: list[str] = []
    i = 0
    n = len(s)
    while True:
        pi = _css_parse_ident_at(s, i)
        if pi is None:
            return None
        parts.append(pi[0])
        i = pi[1]
        if i >= n:
            return parts
        if s[i] != ".":
            return None
        i += 1


def _make_css_where_scope_step(comb: str = " ") -> dict:
    return {
        "comb": comb,
        "ns_kind": "any",
        "ns_uri": "",
        "tag": None,
        "ids": (),
        "classes": (),
        "attrs": (),
        "pseudos": (("where_scope",),),
    }


def _make_css_is_parent_step(parent_steps: list[list[dict]], comb: str = " ") -> dict:
    return {
        "comb": comb,
        "ns_kind": "any",
        "ns_uri": "",
        "tag": None,
        "ids": (),
        "classes": (),
        "attrs": (),
        "pseudos": (("is", parent_steps),),
    }


def _parse_css_scope_prelude(
    prelude: str,
    namespaces: dict[str, str],
    parent_arms: list[tuple[list[dict], int]] | None,
    in_scope_ctx: bool,
    style_parent_nid: int | None,
) -> tuple[int | None, list[list[dict]] | None, list[list[dict]] | None] | None:
    """Parse `@scope [(<start>)] [to (<end>)]` -> `(implicit_nid, start_arms, end_arms)`."""
    s = _trim_css_tok_sep(prelude)
    n = len(s)
    i = 0
    implicit_nid: int | None = None
    start_arms: list[list[dict]] | None = None
    if i < n and s[i] == "(":
        close_p = _find_css_matching_paren(s, i)
        if close_p < 0:
            return None
        start_raw = s[i + 1:close_p]
        parsed_start = _parse_css_selector_list_in_ctx(start_raw, namespaces, parent_arms, in_scope_ctx)
        if parsed_start is None:
            return None
        start_arms = [a[0] for a in parsed_start]
        i = close_p + 1
        while i < n and s[i] in _CSS_TOK_SEP:
            i += 1
    else:
        implicit_nid = style_parent_nid if style_parent_nid is not None else 0

    end_arms: list[list[dict]] | None = None
    if i < n:
        kw = _css_parse_ident_at(s, i)
        if kw is None or _ascii_lower(kw[0]) != "to":
            return None
        i = kw[1]
        if i >= n or s[i] not in _CSS_TOK_SEP:
            return None
        while i < n and s[i] in _CSS_TOK_SEP:
            i += 1
        if i >= n or s[i] != "(":
            return None
        close_p = _find_css_matching_paren(s, i)
        if close_p < 0:
            return None
        end_raw = s[i + 1:close_p]
        i = close_p + 1
        if _trim_css_tok_sep(s[i:]):
            return None
        e_arms: list[list[dict]] = []
        for arm in _split_css_selector_list(end_raw):
            fl = [False, False, False]
            p = _parse_css_selector(arm, namespaces, allow_leading_combinator=True, flags=fl)
            if p is None:
                return None
            steps, _, lead_comb = p
            if fl[2]:
                steps[0]["comb"] = lead_comb
                steps = [_make_css_where_scope_step(" ")] + steps
            elif not fl[0] and not fl[1]:
                steps[0]["comb"] = " "
                steps = [_make_css_where_scope_step(" ")] + steps
            e_arms.append(steps)
        if not e_arms:
            return None
        end_arms = e_arms
    return (implicit_nid, start_arms, end_arms)


def _css_scope_root_matches_start(
    scope: tuple[int | None, list[list[dict]] | None, list[list[dict]] | None],
    dom: list[dict],
    root_nid: int,
    outer_scope_root: int | None,
    cache: dict | None,
) -> bool:
    implicit_nid, start_arms, _ = scope
    if start_arms is None:
        return (not dom[root_nid].get("is_shadow")) and root_nid == implicit_nid
    return any(_css_selects_dom(arm, dom, root_nid, None, cache, outer_scope_root) for arm in start_arms)


def _css_scope_not_limited(
    scope: tuple[int | None, list[list[dict]] | None, list[list[dict]] | None],
    dom: list[dict],
    target_nid: int,
    root_nid: int,
    cache: dict | None,
) -> bool:
    end_arms = scope[2]
    if end_arms is None:
        return True
    cur: int | None = target_nid
    while cur is not None:
        for e_arm in end_arms:
            if _css_selects_dom(e_arm, dom, cur, None, cache, root_nid):
                return False
        if cur == root_nid:
            break
        cur = dom[cur]["parent"]
    return True


def _css_match_scoped_rule(
    steps: list[dict],
    scope_chain: tuple[tuple[int | None, list[list[dict]] | None, list[list[dict]] | None], ...],
    dom: list[dict],
    nid: int,
    cache: dict | None,
) -> int | None:
    """Return minimum scope proximity (hop count to nearest valid scoping root) if `steps`
    matches `dom[nid]` inside `scope_chain`, else `None`."""
    sc_id = id(scope_chain)
    has_end_prefix: list[bool] = []
    any_end = False
    for sc in scope_chain:
        if sc[2] is not None:
            any_end = True
        has_end_prefix.append(any_end)

    def in_chain_at(idx: int, target: int, r: int) -> bool:
        t_key = target if has_end_prefix[idx] else -1
        ck = ("sc_in", sc_id, idx, r, t_key) if cache is not None else None
        if ck is not None and ck in cache:
            return cache[ck]
        sc = scope_chain[idx]
        ok = False
        if _css_scope_not_limited(sc, dom, target, r, cache):
            if idx == 0:
                ok = _css_scope_root_matches_start(sc, dom, r, None, cache)
            else:
                outer_r: int | None = r
                while outer_r is not None:
                    if _css_scope_root_matches_start(sc, dom, r, outer_r, cache):
                        if in_chain_at(idx - 1, target, outer_r):
                            ok = True
                            break
                    outer_r = dom[outer_r]["parent"]
        if ck is not None:
            cache[ck] = ok
        return ok

    last_idx = len(scope_chain) - 1
    r: int | None = nid
    dist = 0
    while r is not None:
        if in_chain_at(last_idx, nid, r):
            if _css_selects_dom(steps, dom, nid, None, cache, r):
                return dist
        r = dom[r]["parent"]
        dist += 1
    return None


def _parse_css_selector_list_in_ctx(
    selectors: str,
    namespaces: dict[str, str],
    parent_arms: list[tuple[list[dict], int]] | None,
    in_scope_ctx: bool,
) -> list[tuple[list[dict], int]] | None:
    p_steps = [a[0] for a in parent_arms] if parent_arms is not None else None
    p_weight = max((a[1] for a in parent_arms), default=0) if parent_arms is not None else 0
    allow_lead = (parent_arms is not None) or in_scope_ctx
    parsed_arms: list[tuple[list[dict], int]] = []
    for sel in _split_css_selector_list(selectors):
        fl = [False, False, False]
        parsed = _parse_css_selector(
            sel,
            namespaces,
            allow_leading_combinator=allow_lead,
            parent_steps=p_steps,
            parent_weight=p_weight,
            flags=fl,
        )
        if parsed is None:
            return None
        steps, weight, lead_comb = parsed
        if parent_arms is not None:
            if fl[2]:
                steps[0]["comb"] = lead_comb
                steps = [_make_css_is_parent_step(p_steps, " ")] + steps
                weight += p_weight
            elif not fl[0]:
                steps[0]["comb"] = " "
                steps = [_make_css_is_parent_step(p_steps, " ")] + steps
                weight += p_weight
        elif in_scope_ctx:
            if fl[2]:
                steps[0]["comb"] = lead_comb
                steps = [_make_css_where_scope_step(" ")] + steps
            elif not fl[0] and not fl[1]:
                steps[0]["comb"] = " "
                steps = [_make_css_where_scope_step(" ")] + steps
        parsed_arms.append((steps, weight))
    return parsed_arms if parsed_arms else None


def _scan_css_at_rule(s: str, start: int) -> tuple[str, int, str, int, int, bool]:
    """Scan an at-rule starting at `s[start] == '@'`.
    Returns `(at_name_lower, next_pos, prelude, block_open_or_neg1, block_close_or_neg1, had_block)`."""
    n = len(s)
    at_id = _css_parse_ident_at(s, start + 1)
    if at_id is None:
        return ("", n, "", -1, -1, False)
    at_name = _ascii_lower(at_id[0])
    i = at_id[1]
    prelude_start = i
    paren = 0
    bracket = 0
    while i < n:
        u_end = _css_unquoted_url_end(s, i)
        if u_end is not None:
            i = u_end
            continue
        c = s[i]
        if c == "\\":
            i = _skip_css_escape(s, i)
        elif c in ("'", '"'):
            i = _css_string_end(s, i)
        elif c == "(":
            paren += 1
            i += 1
        elif c == ")":
            if paren > 0:
                paren -= 1
            i += 1
        elif c == "[":
            bracket += 1
            i += 1
        elif c == "]":
            if bracket > 0:
                bracket -= 1
            i += 1
        elif c == ";" and paren == 0 and bracket == 0:
            return (at_name, i + 1, s[prelude_start:i], -1, -1, False)
        elif c == "{" and paren == 0 and bracket == 0:
            close_idx, nxt = _find_css_block_end(s, i)
            return (at_name, nxt, s[prelude_start:i], i, close_idx, True)
        else:
            i += 1
    return (at_name, n, s[prelude_start:], -1, -1, False)


_CSS_IMPORT_MAX_DEPTH = 16
_CSS_IMPORT_MAX_COUNT = 64
_CSS_IMPORT_MAX_BYTES = 262144


def _css_hex_nibble(b: int) -> int:
    if 48 <= b <= 57:
        return b - 48
    if 65 <= b <= 70:
        return b - 55
    if 97 <= b <= 102:
        return b - 87
    return -1


def _css_forgiving_base64_decode(data: bytes) -> bytes | None:
    cleaned = bytearray(b for b in data if b not in (9, 10, 12, 13, 32))
    n = len(cleaned)
    if n % 4 == 0:
        if n >= 1 and cleaned[-1] == 61:
            cleaned.pop()
            n -= 1
            if n >= 1 and cleaned[-1] == 61:
                cleaned.pop()
                n -= 1
    if n % 4 == 1:
        return None
    sextets: list[int] = []
    for b in cleaned:
        if 65 <= b <= 90:
            sextets.append(b - 65)
        elif 97 <= b <= 122:
            sextets.append(b - 71)
        elif 48 <= b <= 57:
            sextets.append(b + 4)
        elif b == 43:
            sextets.append(62)
        elif b == 47:
            sextets.append(63)
        else:
            return None
    out = bytearray()
    i = 0
    while i + 4 <= n:
        v = (sextets[i] << 18) | (sextets[i + 1] << 12) | (sextets[i + 2] << 6) | sextets[i + 3]
        out.append((v >> 16) & 0xFF)
        out.append((v >> 8) & 0xFF)
        out.append(v & 0xFF)
        i += 4
    rem = n - i
    if rem == 2:
        out.append(((sextets[i] << 2) | (sextets[i + 1] >> 4)) & 0xFF)
    elif rem == 3:
        out.append(((sextets[i] << 2) | (sextets[i + 1] >> 4)) & 0xFF)
        out.append((((sextets[i + 1] & 0xF) << 4) | (sextets[i + 2] >> 2)) & 0xFF)
    return bytes(out)


def _decode_css_data_url(url: str) -> str | None:
    """Decode a ``data:text/css[,;base64]`` URL for ``@import`` (row 779).
    Strips any ``#fragment`` before decoding, requires MIME type ``text/css``,
    percent-decodes bytes, and supports optional ``;base64``."""
    u = _trim_svg_ws(url)
    if _ascii_lower(u[:5]) != "data:":
        return None
    hash_idx = u.find("#")
    if hash_idx >= 0:
        u = u[:hash_idx]
    comma = u.find(",", 5)
    if comma < 0:
        return None
    meta = u[5:comma]
    payload = u[comma + 1:]
    parts = meta.split(";")
    if _ascii_lower(_trim_svg_ws(parts[0])) != "text/css":
        return None
    is_base64 = len(parts) > 1 and _ascii_lower(_trim_svg_ws(parts[-1])) == "base64"
    pb = payload.encode("utf-8")
    raw = bytearray()
    i = 0
    pn = len(pb)
    while i < pn:
        if pb[i] == 37 and i + 2 < pn:
            hi = _css_hex_nibble(pb[i + 1])
            lo = _css_hex_nibble(pb[i + 2])
            if hi >= 0 and lo >= 0:
                raw.append((hi << 4) | lo)
                i += 3
                continue
        raw.append(pb[i])
        i += 1
    if is_base64:
        decoded = _css_forgiving_base64_decode(bytes(raw))
        if decoded is None:
            return None
        raw = bytearray(decoded)
    # A byte order mark says how the sheet is encoded and is no part of it.
    return bytes(raw).removeprefix(b"\xef\xbb\xbf").decode("utf-8", "replace")


def _parse_css_import_url(prelude: str, pos: int) -> tuple[str, int] | None:
    n = len(prelude)
    while pos < n and prelude[pos] in _CSS_TOK_SEP:
        pos += 1
    if pos >= n:
        return None
    if prelude[pos] in ("'", '"'):
        return _css_parse_string_at(prelude, pos)
    pi = _css_parse_ident_at(prelude, pos)
    if pi is None or _ascii_lower(pi[0]) != "url" or pi[1] >= n or prelude[pi[1]] != "(":
        return None
    j = pi[1] + 1
    while j < n and prelude[j] in _CSS_TOK_SEP:
        j += 1
    if j < n and prelude[j] in ("'", '"'):
        ps = _css_parse_string_at(prelude, j)
        if ps is None:
            return None
        url_str, k = ps
        while k < n and prelude[k] in _CSS_TOK_SEP:
            k += 1
        if k >= n or prelude[k] != ")":
            return None
        return (url_str, k + 1)
    k = j
    while k < n:
        c = prelude[k]
        if c == "\\":
            if k + 1 < n and prelude[k + 1] in ("\n", "\r", "\f"):
                return None
            k = _skip_css_escape(prelude, k)
        elif c in ("'", '"', "("):
            return None
        elif c == ")" or c in _CSS_TOK_SEP:
            break
        else:
            k += 1
    raw_url = prelude[j:k]
    while k < n and prelude[k] in _CSS_TOK_SEP:
        k += 1
    if k >= n or prelude[k] != ")":
        return None
    dec = _css_decode_escapes_in_text(raw_url)
    return (dec, k + 1) if dec is not None else None


def _parse_css_import_prelude(
    prelude: str,
    namespaces: dict[str, str],
    root_vw: float,
    root_vh: float,
) -> tuple[str, tuple[str, list[str] | None] | None, bool] | None:
    """Parse CSS Cascade 5 ``@import`` prelude:
    ``<url|string> [ layer | layer(<layer-name>) ]? [ supports(<cond|decl>) ]? <media-query-list>?``.
    Returns ``(url_str, layer_spec, active)`` or ``None`` if syntactically invalid."""
    parsed_url = _parse_css_import_url(prelude, 0)
    if parsed_url is None:
        return None
    url_str, pos = parsed_url
    n = len(prelude)
    while pos < n and prelude[pos] in _CSS_TOK_SEP:
        pos += 1
    layer_spec: tuple[str, list[str] | None] | None = None
    if pos < n:
        pi = _css_parse_ident_at(prelude, pos)
        if pi is not None and _ascii_lower(pi[0]) == "layer":
            if pi[1] < n and prelude[pi[1]] == "(":
                close_p = _find_css_matching_paren(prelude, pi[1])
                if close_p < 0:
                    return None
                inner = _trim_css_tok_sep(prelude[pi[1] + 1:close_p])
                if not inner or "," in inner:
                    return None
                pn = _parse_css_layer_name(inner)
                if pn is None:
                    return None
                layer_spec = ("named", pn)
                pos = close_p + 1
            else:
                layer_spec = ("anon", None)
                pos = pi[1]
            while pos < n and prelude[pos] in _CSS_TOK_SEP:
                pos += 1
    supports_ok = True
    if pos < n:
        pi = _css_parse_ident_at(prelude, pos)
        if pi is not None and _ascii_lower(pi[0]) == "supports" and pi[1] < n and prelude[pi[1]] == "(":
            res = _css_supports_eval_in_parens(prelude, pi[1], namespaces, 0)
            if res is None:
                return None
            supports_ok, pos = res
            while pos < n and prelude[pos] in _CSS_TOK_SEP:
                pos += 1
    media_str = _trim_css_tok_sep(prelude[pos:])
    media_ok = _eval_css_media_query_list(media_str, root_vw, root_vh) if media_str else True
    return (url_str, layer_spec, supports_ok and media_ok)


def _css_parse_keyframes_name(prelude: str) -> str | None:
    tp = _trim_css_tok_sep(prelude)
    if not tp:
        return None
    if len(tp) >= 2 and tp[0] in ("'", '"') and tp[-1] == tp[0]:
        inner = tp[1:-1]
        return inner if inner else None
    pi = _css_parse_ident_at(tp, 0)
    if pi is not None and pi[1] == len(tp):
        low = _ascii_lower(pi[0])
        if low not in ("none", "initial", "inherit", "unset", "revert", "revert-layer"):
            return pi[0]
    return None


def _parse_css_block(
    s: str,
    rules: list[tuple[list[dict], int, list[tuple[str, str, bool]], int, int, tuple]],
    order_ref: list[int],
    layers: _CssLayerTree,
    namespaces: dict[str, str],
    root_vw: float,
    root_vh: float,
    style_parent_nid: int | None,
    *,
    is_top_level: bool,
    parent_arms: list[tuple[list[dict], int]] | None,
    in_scope_ctx: bool,
    allow_decls: bool,
    layer_id: int,
    scope_chain: tuple,
    depth: int,
    prop_defs_raw: list[tuple[str, str, bool, str | None, int, int]] | None = None,
    import_state: list[int] | None = None,
    include_unread_css: bool = False,
    keyframes_out: set[str] | None = None,
) -> None:
    if depth > 32:
        return
    n = len(s)
    pos = 0
    saw_valid_rule = False
    saw_namespace = False
    pending_decls: list[tuple[str, str, bool]] = []
    in_decl_block = allow_decls

    def flush_pending() -> None:
        nonlocal pending_decls
        if not pending_decls:
            return
        if parent_arms is not None:
            for steps, weight in parent_arms:
                rules.append((steps, weight, pending_decls, order_ref[0], layer_id, scope_chain))
        elif in_scope_ctx:
            rules.append(([_make_css_where_scope_step(" ")], 0, pending_decls, order_ref[0], layer_id, scope_chain))
        order_ref[0] += 1
        pending_decls = []

    while pos < n:
        while pos < n:
            while pos < n and s[pos] in _CSS_TOK_SEP:
                pos += 1
            if is_top_level and s.startswith("<!--", pos):
                pos += 4
            elif is_top_level and s.startswith("-->", pos):
                pos += 3
            elif in_decl_block and pos < n and s[pos] == ";":
                pos += 1
            else:
                break
        if pos >= n:
            break
        if s[pos] == "@":
            at_id = _css_parse_ident_at(s, pos + 1)
            if at_id is not None:
                at_name = _ascii_lower(at_id[0])
                if is_top_level and at_name == "namespace" and pos + 10 <= n and _ascii_lower(s[pos:pos + 10]) == "@namespace" and (pos + 10 == n or s[pos + 10] in _CSS_TOK_SEP or s[pos + 10] in ("'", '"')):
                    ns_entry, tail = _parse_css_namespace_rule(s[pos:])
                    if ns_entry is not None and not saw_valid_rule:
                        namespaces[ns_entry[0]] = ns_entry[1]
                        saw_namespace = True
                    pos = n - len(tail)
                    continue
                at_name, next_pos, prelude, open_idx, close_idx, had_block = _scan_css_at_rule(s, pos)
                if not had_block:
                    if at_name == "layer":
                        raw_names = _split_css_top_level(prelude, ",")
                        parsed_names = [_parse_css_layer_name(rn) for rn in raw_names]
                        if parsed_names and all(pn is not None for pn in parsed_names):
                            for pn in parsed_names:
                                layers.ensure_path(layer_id, pn)
                    elif at_name == "import" and is_top_level and not saw_valid_rule and not saw_namespace:
                        imp = _parse_css_import_prelude(prelude, namespaces, root_vw, root_vh)
                        if imp is not None:
                            url_str, layer_spec, active = imp
                            if active:
                                if layer_spec is None:
                                    imp_layer = layer_id
                                elif layer_spec[0] == "anon":
                                    imp_layer = layers.new_anon(layer_id)
                                else:
                                    imp_layer = layers.ensure_path(layer_id, layer_spec[1])
                                u_trim = _trim_svg_ws(url_str)
                                if _ascii_lower(u_trim[:5]) == "data:":
                                    decoded = _decode_css_data_url(u_trim)
                                    if decoded is not None:
                                        st = import_state if import_state is not None else [0, 0, 0, 0]
                                        d_bytes = len(decoded.encode("utf-8"))
                                        if (
                                            st[0] < _CSS_IMPORT_MAX_DEPTH
                                            and st[1] < _CSS_IMPORT_MAX_COUNT
                                            and st[2] + d_bytes <= _CSS_IMPORT_MAX_BYTES
                                        ):
                                            st[0] += 1
                                            st[1] += 1
                                            st[2] += d_bytes
                                            inner_stripped = _css_close_open_eof(_strip_css_comments(decoded))
                                            _parse_css_block(
                                                inner_stripped, rules, order_ref, layers, {},
                                                root_vw, root_vh, style_parent_nid,
                                                is_top_level=True, parent_arms=None,
                                                in_scope_ctx=False, allow_decls=False,
                                                layer_id=imp_layer, scope_chain=(),
                                                depth=depth + 1, prop_defs_raw=prop_defs_raw,
                                                import_state=st,
                                                include_unread_css=include_unread_css,
                                                keyframes_out=keyframes_out,
                                            )
                                            st[0] -= 1
                                elif u_trim:
                                    if import_state is not None:
                                        import_state[3] = 1
                    pos = next_pos
                    continue
                flush_pending()
                if is_top_level and at_name in _CSS_BLOCK_AT_RULES_FORBIDDING_LATE_NS:
                    saw_valid_rule = True
                inner_body = s[open_idx + 1:close_idx]
                if at_name == "property":
                    if parent_arms is None and prop_defs_raw is not None:
                        p_entry = _parse_css_property_rule_body(prelude, inner_body)
                        if p_entry is not None:
                            prop_defs_raw.append((p_entry[0], p_entry[1], p_entry[2], p_entry[3], layer_id, order_ref[0]))
                            order_ref[0] += 1
                elif at_name == "media":
                    if _eval_css_media_query_list(prelude, root_vw, root_vh):
                        _parse_css_block(
                            inner_body, rules, order_ref, layers, namespaces, root_vw, root_vh, style_parent_nid,
                            is_top_level=False, parent_arms=parent_arms, in_scope_ctx=in_scope_ctx,
                            allow_decls=(parent_arms is not None),
                            layer_id=layer_id, scope_chain=scope_chain, depth=depth + 1,
                            prop_defs_raw=prop_defs_raw,
                            include_unread_css=include_unread_css, keyframes_out=keyframes_out,
                        )
                elif at_name == "supports":
                    if _eval_css_supports_condition(prelude, namespaces):
                        _parse_css_block(
                            inner_body, rules, order_ref, layers, namespaces, root_vw, root_vh, style_parent_nid,
                            is_top_level=False, parent_arms=parent_arms, in_scope_ctx=in_scope_ctx,
                            allow_decls=(parent_arms is not None),
                            layer_id=layer_id, scope_chain=scope_chain, depth=depth + 1,
                            prop_defs_raw=prop_defs_raw,
                            include_unread_css=include_unread_css, keyframes_out=keyframes_out,
                        )
                elif at_name == "layer":
                    tp = _trim_css_tok_sep(prelude)
                    sub_layer: int | None = None
                    if not tp:
                        sub_layer = layers.new_anon(layer_id)
                    elif "," not in tp:
                        pn = _parse_css_layer_name(tp)
                        if pn is not None:
                            sub_layer = layers.ensure_path(layer_id, pn)
                    if sub_layer is not None:
                        _parse_css_block(
                            inner_body, rules, order_ref, layers, namespaces, root_vw, root_vh, style_parent_nid,
                            is_top_level=False, parent_arms=parent_arms, in_scope_ctx=in_scope_ctx,
                            allow_decls=(parent_arms is not None),
                            layer_id=sub_layer, scope_chain=scope_chain, depth=depth + 1,
                            prop_defs_raw=prop_defs_raw,
                            include_unread_css=include_unread_css, keyframes_out=keyframes_out,
                        )
                elif at_name == "scope":
                    sc_parent_arms = None if scope_chain else parent_arms
                    sc_in_scope = bool(scope_chain) or in_scope_ctx
                    sc = _parse_css_scope_prelude(prelude, namespaces, sc_parent_arms, sc_in_scope, style_parent_nid)
                    if sc is not None:
                        _parse_css_block(
                            inner_body, rules, order_ref, layers, namespaces, root_vw, root_vh, style_parent_nid,
                            is_top_level=False, parent_arms=None, in_scope_ctx=True,
                            allow_decls=True,
                            layer_id=layer_id, scope_chain=scope_chain + (sc,), depth=depth + 1,
                            prop_defs_raw=prop_defs_raw,
                            include_unread_css=include_unread_css, keyframes_out=keyframes_out,
                        )
                elif at_name in ("keyframes", "-webkit-keyframes"):
                    if keyframes_out is not None:
                        kf_name = _css_parse_keyframes_name(prelude)
                        if kf_name is not None:
                            keyframes_out.add(kf_name)
                pos = next_pos
                continue

        if in_decl_block:
            # Custom property declaration `--name: ...;` can contain `{...}` in value.
            if s.startswith("--", pos) or s[pos] == "\\":
                pi = _css_parse_ident_at(s, pos)
                if pi is not None and pi[0].startswith("--") and len(pi[0]) > 2:
                    j = pi[1]
                    while j < n and s[j] in _CSS_TOK_SEP:
                        j += 1
                    if j < n and s[j] == ":":
                        i = j + 1
                        paren = 0
                        bracket = 0
                        brace = 0
                        decl_end = n
                        while i < n:
                            u_end = _css_unquoted_url_end(s, i)
                            if u_end is not None:
                                i = u_end
                                continue
                            c = s[i]
                            if c == "\\":
                                i = _skip_css_escape(s, i)
                            elif c in ("'", '"'):
                                i = _css_string_end(s, i)
                            elif c == "(":
                                paren += 1
                                i += 1
                            elif c == ")":
                                if paren > 0:
                                    paren -= 1
                                i += 1
                            elif c == "[":
                                bracket += 1
                                i += 1
                            elif c == "]":
                                if bracket > 0:
                                    bracket -= 1
                                i += 1
                            elif c == "{":
                                brace += 1
                                i += 1
                            elif c == "}":
                                if brace > 0:
                                    brace -= 1
                                i += 1
                            elif c == ";" and paren == 0 and bracket == 0 and brace == 0:
                                decl_end = i
                                i += 1
                                break
                            else:
                                i += 1
                        pending_decls.extend(_parse_css_declarations(s[pos:decl_end], include_unread_css=include_unread_css))
                        pos = i
                        continue
            # Scan until top-level `;` or `{` or EOF
            i = pos
            paren = 0
            bracket = 0
            hit_open = -1
            hit_semi = -1
            while i < n:
                u_end = _css_unquoted_url_end(s, i)
                if u_end is not None:
                    i = u_end
                    continue
                c = s[i]
                if c == "\\":
                    i = _skip_css_escape(s, i)
                elif c in ("'", '"'):
                    i = _css_string_end(s, i)
                elif c == "(":
                    paren += 1
                    i += 1
                elif c == ")":
                    if paren > 0:
                        paren -= 1
                    i += 1
                elif c == "[":
                    bracket += 1
                    i += 1
                elif c == "]":
                    if bracket > 0:
                        bracket -= 1
                    i += 1
                elif c == ";" and paren == 0 and bracket == 0:
                    hit_semi = i
                    break
                elif c == "{" and paren == 0 and bracket == 0:
                    hit_open = i
                    break
                else:
                    i += 1
            if hit_open >= 0:
                flush_pending()
                close_idx, next_pos = _find_css_block_end(s, hit_open)
                selectors = s[pos:hit_open]
                body = s[hit_open + 1:close_idx]
                nested_arms = _parse_css_selector_list_in_ctx(selectors, namespaces, parent_arms, in_scope_ctx)
                if nested_arms is not None:
                    _parse_css_block(
                        body, rules, order_ref, layers, namespaces, root_vw, root_vh, style_parent_nid,
                        is_top_level=False, parent_arms=nested_arms, in_scope_ctx=False,
                        allow_decls=True,
                        layer_id=layer_id, scope_chain=scope_chain, depth=depth + 1,
                        prop_defs_raw=prop_defs_raw,
                        include_unread_css=include_unread_css, keyframes_out=keyframes_out,
                    )
                pos = next_pos
                continue
            decl_end = hit_semi if hit_semi >= 0 else n
            pending_decls.extend(_parse_css_declarations(s[pos:decl_end], include_unread_css=include_unread_css))
            pos = (hit_semi + 1) if hit_semi >= 0 else n
            continue

        # Top-level or conditional at-rule outside a style rule: scan for `{`
        open_idx = -1
        i = pos
        paren = 0
        bracket = 0
        while i < n:
            u_end = _css_unquoted_url_end(s, i)
            if u_end is not None:
                i = u_end
                continue
            c = s[i]
            if c == "\\":
                i = _skip_css_escape(s, i)
            elif c in ("'", '"'):
                i = _css_string_end(s, i)
            elif c == "(":
                paren += 1
                i += 1
            elif c == ")":
                if paren > 0:
                    paren -= 1
                i += 1
            elif c == "[":
                bracket += 1
                i += 1
            elif c == "]":
                if bracket > 0:
                    bracket -= 1
                i += 1
            elif c == "{" and paren == 0 and bracket == 0:
                open_idx = i
                break
            else:
                i += 1
        if open_idx < 0:
            break
        close_idx, next_pos = _find_css_block_end(s, open_idx)
        selectors = s[pos:open_idx]
        body = s[open_idx + 1:close_idx]
        parsed_arms = _parse_css_selector_list_in_ctx(selectors, namespaces, None, in_scope_ctx)
        if parsed_arms is not None:
            saw_valid_rule = True
            _parse_css_block(
                body, rules, order_ref, layers, namespaces, root_vw, root_vh, style_parent_nid,
                is_top_level=False, parent_arms=parsed_arms, in_scope_ctx=False,
                allow_decls=True,
                layer_id=layer_id, scope_chain=scope_chain, depth=depth + 1,
                prop_defs_raw=prop_defs_raw,
                include_unread_css=include_unread_css, keyframes_out=keyframes_out,
            )
        else:
            order_ref[0] += 1
        pos = next_pos

    flush_pending()


def _parse_css_stylesheet(
    text: str,
    order_start: int = 0,
    layers: _CssLayerTree | None = None,
    root_vw: float = 0.0,
    root_vh: float = 0.0,
    style_parent_nid: int | None = None,
    prop_defs_raw: list[tuple[str, str, bool, str | None, int, int]] | None = None,
    import_state: list[int] | None = None,
    include_unread_css: bool = False,
    keyframes_out: set[str] | None = None,
) -> tuple[list[tuple[list[dict], int, list[tuple[str, str, bool]], int, int, tuple]], int]:
    stripped = _css_close_open_eof(_strip_css_comments(text))
    rules: list[tuple[list[dict], int, list[tuple[str, str, bool]], int, int, tuple]] = []
    order_ref = [order_start]
    layer_tree = layers if layers is not None else _CssLayerTree()
    namespaces: dict[str, str] = {}
    st = import_state if import_state is not None else [0, 0, 0, 0]
    _parse_css_block(
        stripped, rules, order_ref, layer_tree, namespaces, root_vw, root_vh, style_parent_nid,
        is_top_level=True, parent_arms=None, in_scope_ctx=False, allow_decls=False,
        layer_id=0, scope_chain=(), depth=0, prop_defs_raw=prop_defs_raw, import_state=st,
        include_unread_css=include_unread_css, keyframes_out=keyframes_out,
    )
    return rules, order_ref[0]


_CSS_FONT_SIZE_WORDS: frozenset[str] = frozenset({
    "xx-small", "x-small", "small", "medium", "large",
    "x-large", "xx-large", "xxx-large", "smaller", "larger",
})
_CSS_FONT_WEIGHT_WORDS: frozenset[str] = frozenset({"normal", "bold", "bolder", "lighter"})
_CSS_FONT_STRETCH_WORDS: frozenset[str] = frozenset({
    "ultra-condensed", "extra-condensed", "condensed", "semi-condensed",
    "semi-expanded", "expanded", "extra-expanded", "ultra-expanded",
})
_CSS_FONT_LONGHANDS: tuple[str, ...] = (
    "font-style", "font-variant", "font-weight", "font-size", "line-height", "font-family",
)
_CSS_FONT_VAR_PREFIX = "\x00font:"
_CSS_FV_VAR_PREFIX = "\x00fv:"
_CSS_FS_VAR_PREFIX = "\x00fs:"
_CSS_UNREAD_RESET_VAR_PREFIX = "\x00ur:"
_CSS_UNREAD_SH_VAR_PREFIX = "\x00ush:"
_CSS_MASK_VAR_PREFIX = "\x00mask:"
_CSS_TD_STYLE_VAR_PREFIX = "\x00td-style:"
_CSS_TD_THICK_VAR_PREFIX = "\x00td-thick:"
_CSS_OVX_VAR_PREFIX = "\x00ovx:"
_CSS_FVC_VAR_PREFIX = "\x00fvc:"
_CSS_WSC_VAR_PREFIX = "\x00wsc:"
_CSS_TEXT_DECORATION_WORDS: frozenset[str] = frozenset({"underline", "overline", "line-through", "blink"})
_CSS_TEXT_DECORATION_STYLE_WORDS: frozenset[str] = frozenset({"solid", "double", "dotted", "dashed", "wavy"})
_CSS_FONT_VARIANT_WORDS: frozenset[str] = frozenset({
    "normal", "none", "small-caps", "all-small-caps", "petite-caps",
    "all-petite-caps", "unicase", "titling-caps",
})
_CSS_DOMINANT_BASELINE_WORDS: frozenset[str] = frozenset({
    "auto", "alphabetic", "ideographic", "middle", "central", "mathematical",
    "hanging", "use-script", "no-change", "reset-size",
    "text-before-edge", "text-after-edge",
})
_CSS_ALIGNMENT_BASELINE_WORDS: frozenset[str] = frozenset({
    "auto", "baseline", "before-edge", "text-before-edge", "middle", "central",
    "after-edge", "text-after-edge", "ideographic", "alphabetic", "hanging", "mathematical",
})
_CSS_DISPLAY_WORDS: frozenset[str] = frozenset({
    "inline", "block", "list-item", "inline-block", "table", "inline-table",
    "table-row-group", "table-header-group", "table-footer-group", "table-row",
    "table-column-group", "table-column", "table-cell", "table-caption",
    "none", "flex", "inline-flex", "grid", "inline-grid", "contents", "flow-root",
})
_CSS_BLEND_WORDS: frozenset[str] = frozenset({
    "normal", "multiply", "screen", "overlay", "darken", "lighten",
    "color-dodge", "color-burn", "hard-light", "soft-light", "difference",
    "exclusion", "hue", "saturation", "color", "luminosity", "plus-lighter",
})
_CSS_WRITING_MODE_WORDS: frozenset[str] = frozenset({
    "horizontal-tb", "vertical-rl", "vertical-lr", "sideways-rl", "sideways-lr",
    "lr", "lr-tb", "rl", "rl-tb", "tb", "tb-rl",
})
_CSS_FORBIDDEN_FAMILY_IDENTS: frozenset[str] = frozenset({
    "initial", "inherit", "unset", "revert", "revert-layer", "default",
})
_CSS_GENERIC_FONT_FAMILIES: frozenset[str] = frozenset({
    "serif", "sans-serif", "monospace", "cursive", "fantasy",
    "system-ui", "math", "-webkit-body",
})


def _parse_css_alpha(raw: str) -> float | None:
    """Parse CSS `<alpha-value>`: strict `<number>` or `<number>%`."""
    return _parse_css_scale_arg(raw)


def _is_valid_css_dasharray(raw: str) -> bool:
    s = _trim_svg_ws(raw)
    if not s:
        return False
    if _ascii_lower(s) == "none":
        return True
    toks = _split_comma_wsp(s)
    if not toks:
        return False
    return all(_is_valid_css_geometry_length(t, True) for t in toks)


def _parse_css_font_weight_num(raw: str) -> str | None:
    """Parse a numeric or CSS-math `font-weight` token (CSS Fonts 4: bare `[1, 1000]`,
    math clamped to `[1, 1000]`)."""
    s = _trim_svg_ws(raw)
    if not s:
        return None
    if _is_css_calc(s):
        v = _parse_css_number(s)
        if v is None:
            return None
        return _fmt(max(1.0, min(1000.0, v)))
    v = _parse_svg_number_strict(s)
    return s if (v is not None and 1.0 <= v <= 1000.0) else None


def _parse_css_font_angle_deg(raw: str) -> float | None:
    """Parse `<angle>` for `font-style: oblique <angle>` (unit required even for 0)."""
    s = _trim_svg_ws(raw)
    if not s or _parse_svg_number_strict(s) is not None:
        return None
    return _parse_css_angle_deg(s)


def _is_valid_css_font_style(raw: str) -> bool:
    s = _trim_svg_ws(raw)
    low = _ascii_lower(s)
    if low in ("normal", "italic", "oblique"):
        return True
    if low.startswith("oblique") and len(s) > 7 and s[7] in _SVG_WS:
        ang = _parse_css_font_angle_deg(s[7:])
        return ang is not None and -90.0 <= ang <= 90.0
    return False


def _is_valid_css_line_height(raw: str) -> bool:
    s = _trim_svg_ws(raw)
    if not s:
        return False
    if _ascii_lower(s) == "normal":
        return True
    if _is_css_calc(s):
        if _eval_css_calc(s, mode="number", allow_pct=False, pct_as_number=False) is not None:
            return True
        return (
            _eval_css_calc(
                s,
                mode="length",
                whole=100.0,
                font=16.0,
                root_font=16.0,
                root_vw=100.0,
                root_vh=100.0,
                allow_unitless=False,
                allow_pct=True,
            )
            is not None
        )
    v = _parse_svg_number_strict(s)
    if v is not None:
        return v >= 0.0
    return _is_valid_css_geometry_length(s, True, calc_allow_unitless=False)


def _resolve_line_height_px(
    raw: str, font: float, root_font: float, root_vw: float, root_vh: float
) -> float | None:
    s = _trim_svg_ws(raw)
    if not s or _ascii_lower(s) == "normal":
        return None
    if _is_css_calc(s):
        num = _eval_css_calc(s, mode="number", allow_pct=False, pct_as_number=False)
        if num is not None:
            return max(0.0, num) * font
        px = _eval_css_calc(
            s,
            mode="length",
            whole=font,
            font=font,
            root_font=root_font,
            root_vw=root_vw,
            root_vh=root_vh,
            allow_unitless=False,
            allow_pct=True,
        )
        return max(0.0, px) if px is not None else None
    num = _parse_svg_number_strict(s)
    if num is not None:
        return num * font if num >= 0.0 else None
    px = _flatten_svg_length_px(s, font, font, root_font, root_vw, root_vh)
    return px if (px is not None and px >= 0.0) else None


def _next_css_font_token(s: str, i: int) -> tuple[str, int]:
    """Read one CSS `font` shorthand token starting at `i`, stopping at
    top-level ASCII whitespace, `/`, quotes, or immediately after a closing `)`."""
    n = len(s)
    while i < n and s[i] in _SVG_WS:
        i += 1
    start = i
    depth = 0
    while i < n:
        c = s[i]
        if c == "(":
            depth += 1
        elif c == ")" and depth > 0:
            depth -= 1
            if depth == 0:
                i += 1
                break
        elif depth == 0 and (c in _SVG_WS or c in ("/", '"', "'")):
            break
        i += 1
    return s[start:i], i


def _expand_css_font_shorthand(raw: str) -> list[tuple[str, str]] | None:
    """Expand a CSS `font` shorthand (or CSS-wide keyword) into its six longhands."""
    s = _trim_svg_ws(raw)
    if not s:
        return None
    low_all = _ascii_lower(s)
    if low_all in _CSS_WIDE_KEYWORDS:
        return [(p, low_all) for p in _CSS_FONT_LONGHANDS]
    style = "normal"
    variant = "initial"
    weight = "normal"
    seen_style = False
    seen_variant = False
    seen_weight = False
    seen_stretch = False
    words = 0  # before the size: a style, a variant, a weight and a width, or `normal` for one
    n = len(s)
    i = 0
    while True:
        tok, next_i = _next_css_font_token(s, i)
        if not tok:
            return None
        low = _ascii_lower(tok)
        if next_i < n and s[next_i] == "/":
            size_tok = tok
            i = next_i
            break
        if low == "normal":
            i = next_i
        elif low == "italic":
            if seen_style:
                return None
            seen_style = True
            style = "italic"
            i = next_i
        elif low == "oblique":
            if seen_style:
                return None
            seen_style = True
            peek, peek_end = _next_css_font_token(s, next_i)
            ang = _parse_css_font_angle_deg(peek) if peek else None
            if ang is not None and -90.0 <= ang <= 90.0 and not (peek_end < n and s[peek_end] == "/"):
                style = "normal" if ang == 0.0 else f"oblique {_ascii_lower(peek)}"
                i = peek_end
            else:
                style = "oblique"
                i = next_i
        elif low == "small-caps":
            if seen_variant:
                return None
            seen_variant = True
            variant = "small-caps"
            i = next_i
        elif low in ("bold", "bolder", "lighter"):
            if seen_weight:
                return None
            seen_weight = True
            weight = low
            i = next_i
        elif (wv := _parse_css_font_weight_num(tok)) is not None:
            if seen_weight:
                return None
            seen_weight = True
            weight = wv
            i = next_i
        elif low in _CSS_FONT_STRETCH_WORDS:
            if seen_stretch:
                return None
            seen_stretch = True
            i = next_i
        else:
            size_tok = tok
            i = next_i
            break
        words += 1
    if words > 4:
        return None
    size_low = _ascii_lower(size_tok)
    if size_low in _CSS_FONT_SIZE_WORDS:
        size_norm = size_low
    else:
        bare = _parse_svg_number_strict(size_tok)
        if bare is not None and bare != 0.0:
            return None
        if not _is_valid_css_geometry_length(size_tok, True, calc_allow_unitless=False):
            return None
        size_norm = size_tok
    while i < n and s[i] in _SVG_WS:
        i += 1
    line_norm = "initial"
    if i < n and s[i] == "/":
        i += 1
        lh_tok, i = _next_css_font_token(s, i)
        if not lh_tok:
            return None
        if _ascii_lower(lh_tok) != "normal":
            if _is_valid_css_line_height(lh_tok):
                line_norm = lh_tok
            else:
                return None
    family = _trim_svg_ws(s[i:])
    if not family or not _is_valid_css_font_family(family):
        return None
    return [
        ("font-style", style),
        ("font-variant", variant),
        ("font-weight", weight),
        ("font-size", size_norm),
        ("line-height", line_norm),
        ("font-family", family),
    ]


def _css_font_shorthand_stretch(raw: str) -> str:
    """Extract the `<font-width-css3>` keyword from a valid CSS `font` shorthand,
    returning `"normal"` when omitted (CSS Fonts 4 §4.3)."""
    s = _trim_svg_ws(raw)
    low_all = _ascii_lower(s)
    if low_all in _CSS_WIDE_KEYWORDS:
        return low_all
    n = len(s)
    i = 0
    for _ in range(5):
        tok, next_i = _next_css_font_token(s, i)
        if not tok or (next_i < n and s[next_i] == "/"):
            break
        low = _ascii_lower(tok)
        if low in _CSS_FONT_STRETCH_WORDS:
            return low
        if low == "oblique":
            peek, peek_end = _next_css_font_token(s, next_i)
            ang = _parse_css_font_angle_deg(peek) if peek else None
            if ang is not None and -90.0 <= ang <= 90.0 and not (peek_end < n and s[peek_end] == "/"):
                i = peek_end
                continue
        elif low not in ("normal", "italic", "small-caps", "bold", "bolder", "lighter") and _parse_css_font_weight_num(tok) is None:
            break
        i = next_i
    return "normal"


def _split_svg_ws(s: str) -> list[str]:
    return [t for t in re.split(r"[ \t\n\f\r]+", s) if t]


def _split_css_ws_tokens(s: str) -> list[str]:
    """Split on ASCII SVG whitespace outside `(...)` parentheses."""
    out: list[str] = []
    n = len(s)
    i = 0
    while i < n:
        while i < n and s[i] in _SVG_WS:
            i += 1
        if i >= n:
            break
        start = i
        depth = 0
        while i < n:
            c = s[i]
            if c == "(":
                depth += 1
            elif c == ")" and depth > 0:
                depth -= 1
            elif depth == 0 and c in _SVG_WS:
                break
            i += 1
        out.append(s[start:i])
    return out


# Every length unit CSS has, for a value that is only asked whether CSS takes it.
# Mirrors Rust `CSS_LENGTH_UNITS` and Swift `cssLengthUnits`.
_CSS_LENGTH_UNITS: frozenset[str] = frozenset((
    "px in cm mm q pt pc % em rem ex rex ch rch ic ric lh rlh cap rcap "
    "vw vh vi vb vmin vmax svw svh svi svb svmin svmax lvw lvh lvi lvb lvmin lvmax "
    "dvw dvh dvi dvb dvmin dvmax cqw cqh cqi cqb cqmin cqmax"
).split())


def _is_valid_css_decoration_thickness(tok: str, is_css: bool) -> bool:
    low = _ascii_lower(tok)
    if low in ("auto", "from-font"):
        return True
    parsed = _split_css_number_and_unit(tok)
    if parsed is None:
        return False
    v, unit = parsed
    # A bare number is a length in an SVG attribute, and in CSS only zero is.
    return _ascii_lower(unit) in _CSS_LENGTH_UNITS or (unit == "" and (v == 0.0 or not is_css))


def _parse_css_text_decoration_parts(raw: str, is_css: bool) -> tuple[str, str | None, str | None] | None:
    """Parse CSS `text-decoration` shorthand (`<line> || <style> || <color> || <thickness>`),
    returning `(lines_or_none, style_or_none, thickness_or_none)`."""
    s = _trim_svg_ws(raw)
    if not s:
        return None
    toks = _split_css_ws_tokens(s)
    if not toks:
        return None
    has_none = False
    lines: list[str] = []
    style: str | None = None
    thickness: str | None = None
    has_color = False
    for tok in toks:
        low = _ascii_lower(tok)
        if low == "none":
            if has_none or lines:
                return None
            has_none = True
        elif low in _CSS_TEXT_DECORATION_WORDS:
            if has_none or low in lines:
                return None
            lines.append(low)
        elif low in _CSS_TEXT_DECORATION_STYLE_WORDS:
            if style is not None:
                return None
            style = low
        elif _is_valid_css_decoration_thickness(tok, is_css):
            if thickness is not None:
                return None
            thickness = low
        elif low == "currentcolor" or _is_valid_color_value(tok):
            if has_color:
                return None
            has_color = True
        else:
            return None
    return (" ".join(lines) if lines else "none", style, thickness)


def _parse_css_text_decoration(raw: str, is_css: bool) -> str | None:
    """Parse CSS `text-decoration` shorthand (`<line> || <style> || <color> || <thickness>`),
    returning canonical lowercase space-joined line words or `"none"`."""
    parsed = _parse_css_text_decoration_parts(raw, is_css)
    return parsed[0] if parsed is not None else None


def _parse_css_text_decoration_line(raw: str) -> str | None:
    """Parse CSS `text-decoration-line` (`none | [ underline || overline || line-through || blink ]`)."""
    s = _trim_svg_ws(raw)
    if not s:
        return None
    toks = _split_css_ws_tokens(s)
    if not toks:
        return None
    if len(toks) == 1 and _ascii_lower(toks[0]) == "none":
        return "none"
    lines: list[str] = []
    for tok in toks:
        low = _ascii_lower(tok)
        if low in _CSS_TEXT_DECORATION_WORDS and low not in lines:
            lines.append(low)
        else:
            return None
    return " ".join(lines) if lines else None


def _is_css_ident_start(c: str) -> bool:
    o = ord(c)
    return (65 <= o <= 90) or (97 <= o <= 122) or c == "_" or o >= 0x80


def _is_css_ident_char(c: str) -> bool:
    o = ord(c)
    return _is_css_ident_start(c) or (48 <= o <= 57) or c == "-"


def _is_valid_css_ident(tok: str) -> bool:
    n = len(tok)
    if n == 0:
        return False
    i = 0
    if tok[0] == "-":
        if n < 2:
            return False
        if tok[1] == "-":
            i = 2
        elif tok[1] == "\\":
            if n < 3 or tok[2] in ("\n", "\r", "\f"):
                return False
            i = 3
        elif _is_css_ident_start(tok[1]):
            i = 2
        else:
            return False
    elif tok[0] == "\\":
        if n < 2 or tok[1] in ("\n", "\r", "\f"):
            return False
        i = 2
    elif _is_css_ident_start(tok[0]):
        i = 1
    else:
        return False
    while i < n:
        c = tok[i]
        if c == "\\":
            if i + 1 >= n or tok[i + 1] in ("\n", "\r", "\f"):
                return False
            i += 2
        elif _is_css_ident_char(c):
            i += 1
        else:
            return False
    return True


def _is_valid_css_font_family(raw: str) -> bool:
    s = _trim_svg_ws(raw)
    if not s:
        return False
    items: list[str] = []
    start = 0
    i = 0
    n = len(s)
    while i < n:
        c = s[i]
        if c in ("'", '"'):
            end = _css_string_end(s, i)
            if end < n and s[end] in ("\n", "\r", "\f"):
                return False
            i = end
        elif c == ",":
            items.append(s[start:i])
            start = i + 1
            i += 1
        else:
            i += 1
    items.append(s[start:])
    for item in items:
        t = _trim_svg_ws(item)
        if not t:
            return False
        if t[0] in ("'", '"'):
            end = _css_string_end(t, 0)
            if end < len(t) and t[end] in ("\n", "\r", "\f"):
                return False
            if _trim_svg_ws(t[end:]):
                return False
        else:
            if "'" in t or '"' in t:
                return False
            toks = _split_svg_ws(t)
            if not toks:
                return False
            if len(toks) == 1 and _ascii_lower(toks[0]) in _CSS_FORBIDDEN_FAMILY_IDENTS:
                return False
            if len(toks) > 1 and _ascii_lower(toks[0]) in _CSS_GENERIC_FONT_FAMILIES:
                return False
            if not all(_is_valid_css_ident(tok) for tok in toks):
                return False
    return True


def _family_items(families: str) -> list[str]:
    """The names of a family's list, each with the spaces around it. A comma inside a
    name in quotes parts nothing, and a quote opens a string only where a name begins:
    the apostrophe of a name saved bare is a letter of it."""
    items: list[str] = []
    start = i = 0
    fresh = True
    while i < len(families):
        c = families[i]
        if fresh and c in ("'", '"'):
            i = _css_string_end(families, i)
            fresh = False
            continue
        if c == ",":
            items.append(families[start:i])
            start = i + 1
            fresh = True
        elif _trim_svg_ws(c):
            fresh = False
        i += 1
    items.append(families[start:])
    return items


def _family_to_css(families: str) -> str:
    """A family as a file says it (row 707): a name that CSS cannot take bare
    (`Source Sans 3`, `.SF NS`, `inherit`) stands in quotes, for a browser refuses the
    whole list otherwise and draws its default face. The others stand as they are."""
    def said(item: str) -> str:
        name = _trim_svg_ws(item)
        if not name or _is_valid_css_font_family(name):
            return item
        quote = '"' if "'" in name and '"' not in name else "'"
        inside = name.replace("\\", "\\\\").replace(quote, "\\" + quote)
        return item.replace(name, quote + inside + quote, 1)
    return ",".join(said(item) for item in _family_items(families))


def _family_from_css(families: str) -> str:
    """The family that `_family_to_css` said: quotes come off a name that could not
    stand without them. They stay on any other (`'Arial'` is the file's own choice,
    `'serif'` a face of that name), and round a comma, which would make it two."""
    def read(item: str) -> str:
        said = _trim_svg_ws(item)
        if len(said) < 2 or said[0] not in ("'", '"') or said[-1] != said[0]:
            return item
        name, i, inside = "", 0, said[1:-1]
        while i < len(inside):
            if inside[i] == "\\":
                i += 1
                if inside[i:i + 1] not in ("\\", "'", '"'):
                    return item
            elif inside[i] == said[0]:
                return item
            name += inside[i]
            i += 1
        if ("," in name or name != _trim_svg_ws(name) or name[:1] in ("", "'", '"')
                or _is_valid_css_font_family(name)):
            return item
        return item.replace(said, name, 1)
    return ",".join(read(item) for item in _family_items(families))


def _css_unescape_words(s: str) -> str:
    """Decodes the escapes of a CSS value inside its words, so that `\72 ed` is
    `red` and `#\66 00` is `#f00` (CSS Syntax 3 §4.3.7). A string and an
    unquoted `url()` stay as they are, and so does an escape that would not be a
    letter of a word: a sign, or a digit where a word can not hold one (first,
    after a first `-`, or in a number)."""
    out: list[str] = []
    # The word that `out` ends with, and what stands before it.
    said, before = "", ""
    i = 0
    while i < len(s):
        c = s[i]
        end = i + 1
        dec = None
        if c in ("'", '"'):
            end = _css_string_end(s, i)
        elif (url_end := _css_unquoted_url_end(s, i)) is not None:
            end = url_end
        elif c == "\\" and (dec := _css_decode_escape(s, i)) is not None:
            end = dec[1]
            number = said.lstrip("-")[:1] in tuple("0123456789")
            no_digit = before != "#" and (said in ("", "-") or number)
            if _is_css_ident_char(dec[0]) and not (dec[0] in "0123456789" and no_digit):
                out.append(dec[0])
                said += dec[0]
                i = end
                continue
        out.append(s[i:end])
        if end > i + 1 or not _is_css_ident_char(c):
            said, before = "", s[end - 1]
        else:
            said += c
        i = end
    return "".join(out)


def _normalize_css_presentation_value(
    prop: str,
    raw: str,
    allow_css_wide: bool = True,
    is_css: bool = True,
) -> str | None:
    """Validate and normalize one CSS/SVG presentation property value against Chrome's
    grammar (Row 702). Lowercases accepted keywords while preserving family names,
    URLs, and IDs. For the SVG `font-family` attribute (`is_css=False`), any non-blank
    value is preserved so files saved by our apps with unquoted names like
    `Source Sans 3` or `.SF NS` reopen with their font intact."""
    s = _trim_svg_ws(raw)
    if not s:
        return None
    if prop != "font-family" and "\\" in s:
        s = _css_unescape_words(s)
    low = _ascii_lower(s)
    if allow_css_wide and low in _CSS_WIDE_KEYWORDS:
        return low
    if prop in ("fill", "stroke"):
        return s if _is_valid_paint_value(s) else None
    if prop in ("color", "stop-color", "flood-color", "lighting-color"):
        return s if _is_valid_color_value(s) else None
    if prop == "transform":
        return s if _is_valid_css_transform(s) else None
    if prop == "transform-origin":
        return s if _is_valid_css_transform_origin(s) else None
    if prop == "transform-box":
        return low if _is_valid_css_transform_box(s) else None
    if prop == "translate":
        return s if _is_valid_css_translate(s) else None
    if prop == "rotate":
        return s if _is_valid_css_rotate(s) else None
    if prop == "scale":
        return s if _is_valid_css_scale(s) else None
    if prop in ("opacity", "fill-opacity", "stroke-opacity", "stop-opacity", "flood-opacity"):
        v = _parse_css_alpha(s)
        if v is None:
            return None
        clamped = max(0.0, min(1.0, v))
        if clamped != v or _parse_svg_number_strict(s) is None:
            return _fmt_full(clamped)
        return s
    if prop == "stroke-width":
        return s if _is_valid_css_geometry_length(s, True) else None
    if prop == "stroke-dashoffset":
        return s if _is_valid_css_geometry_length(s, False) else None
    if prop == "stroke-miterlimit":
        if _is_css_calc(s):
            v = _parse_css_number(s)
            return _fmt(max(1.0, v)) if v is not None else None
        v = _parse_svg_number_strict(s)
        return s if (v is not None and v >= 0.0) else None
    if prop == "stroke-dasharray":
        if low == "none":
            return "none"
        return s if _is_valid_css_dasharray(s) else None
    if prop == "stroke-linecap":
        return low if low in ("butt", "round", "square") else None
    if prop == "stroke-linejoin":
        return low if low in ("miter", "round", "bevel") else None
    if prop in ("fill-rule", "clip-rule"):
        return low if low in ("nonzero", "evenodd") else None
    if prop == "font-size":
        if low in _CSS_FONT_SIZE_WORDS:
            return low
        return s if _is_valid_css_geometry_length(s, True, calc_allow_unitless=not is_css) else None
    if prop == "font-weight":
        return low if low in _CSS_FONT_WEIGHT_WORDS else _parse_css_font_weight_num(s)
    if prop == "font-style":
        if not _is_valid_css_font_style(s):
            return None
        if low.startswith("oblique") and len(s) > 7 and s[7] in _SVG_WS and _parse_css_font_angle_deg(s[7:]) == 0.0:
            return "normal"
        return low
    if prop == "line-height":
        if low == "normal":
            return "normal"
        return s if _is_valid_css_line_height(s) else None
    if prop in ("letter-spacing", "word-spacing"):
        if low == "normal":
            return "normal"
        return s if _is_valid_css_geometry_length(s, False) else None
    if prop == "text-anchor":
        return low if low in ("start", "middle", "end") else None
    if prop == "direction":
        return low if low in ("ltr", "rtl") else None
    if prop == "text-decoration":
        return _parse_css_text_decoration(s, is_css)
    if prop == "text-decoration-line":
        return _parse_css_text_decoration_line(s)
    if prop == "text-decoration-style":
        return low if low in _CSS_TEXT_DECORATION_STYLE_WORDS else None
    if prop == "text-decoration-thickness":
        return low if _is_valid_css_decoration_thickness(s, is_css) else None
    if prop == "font-variant":
        return low if low in _CSS_FONT_VARIANT_WORDS else None
    if prop == "font-variant-caps":
        if low in ("normal", "small-caps"):
            return low
        if low in ("all-small-caps", "petite-caps", "all-petite-caps", "unicase", "titling-caps"):
            return "normal"
        return None
    if prop == "white-space-collapse":
        if low == "collapse":
            return "normal"
        if low in ("preserve", "preserve-spaces"):
            return "pre"
        if low == "break-spaces":
            return "break-spaces"
        if low == "preserve-breaks":
            return "pre-line"
        return None
    if prop == "baseline-shift":
        if low in ("baseline", "sub", "super"):
            return low
        return s if _is_valid_css_geometry_length(s, False) else None
    if prop == "dominant-baseline":
        return low if low in _CSS_DOMINANT_BASELINE_WORDS else None
    if prop == "alignment-baseline":
        return low if low in _CSS_ALIGNMENT_BASELINE_WORDS else None
    if prop == "font-family":
        if not is_css:
            return s
        return s if _is_valid_css_font_family(s) else None
    if prop == "display":
        return low if low in _CSS_DISPLAY_WORDS else None
    if prop == "visibility":
        return low if low in ("visible", "hidden", "collapse") else None
    if prop == "white-space":
        return low if low in ("normal", "pre", "nowrap", "pre-wrap", "pre-line", "break-spaces") else None
    if prop == "mix-blend-mode":
        return low if low in _CSS_BLEND_WORDS else None
    if prop == "isolation":
        return low if low in ("auto", "isolate") else None
    if prop == "writing-mode":
        return low if low in _CSS_WRITING_MODE_WORDS else None
    if prop == "unicode-bidi":
        return low if low in ("normal", "embed", "isolate", "bidi-override", "isolate-override", "plaintext") else None
    if prop == "paint-order":
        return _normalize_css_paint_order(s)
    if prop == "mask-type":
        return low if low in ("luminance", "alpha") else None
    if prop == "mask-mode":
        return low if low in ("alpha", "luminance", "match-source") else None
    if prop == "mask":
        return s if _is_valid_css_mask_value(s, allow_unitless=not is_css) else None
    if prop == "clip-path":
        return s if _is_valid_css_clip_path(s) else None
    if prop == "overflow":
        toks = _split_svg_ws(low)
        if 1 <= len(toks) <= 2 and all(w in ("visible", "hidden", "clip", "scroll", "auto") for w in toks):
            return toks[0]
        return None
    if prop in ("overflow-x", "overflow-inline"):
        return low if low in ("visible", "hidden", "clip", "scroll", "auto") else None
    if prop == "text-transform":
        if is_css:
            toks = _split_svg_ws(low)
            if toks == ["none"]:
                return "none"
            if not toks or len(toks) > 3:
                return None
            n_case = 0
            n_fw = 0
            n_fsk = 0
            for t in toks:
                if t in ("capitalize", "uppercase", "lowercase"):
                    n_case += 1
                    if n_case > 1:
                        return None
                elif t == "full-width":
                    n_fw += 1
                    if n_fw > 1:
                        return None
                elif t == "full-size-kana":
                    n_fsk += 1
                    if n_fsk > 1:
                        return None
                else:
                    return None
            return " ".join(toks)
        if low in _CSS_TEXT_TRANSFORM_WORDS:
            return low
        return s
    if prop == "font-stretch":
        if is_css:
            return low if _unread_is_valid_font_stretch(s) else None
        return s
    if prop == "font-size-adjust":
        if is_css:
            return low if _unread_is_valid_font_size_adjust(s) else None
        return s
    return s


def _normalize_css_paint_order(raw: str) -> str | None:
    """Validate SVG 2 `paint-order` (`normal | [ fill || stroke || markers ]`),
    normalizing to `"stroke"` when stroke precedes fill and `"normal"` otherwise."""
    low = _ascii_lower(raw)
    if low == "normal":
        return "normal"
    toks = [t for t in _split_svg_ws(low) if t]
    if not toks or len(toks) > 3:
        return None
    seen: list[str] = []
    for t in toks:
        if t not in ("fill", "stroke", "markers") or t in seen:
            return None
        seen.append(t)
    for k in ("fill", "stroke", "markers"):
        if k not in seen:
            seen.append(k)
    return "stroke" if seen.index("stroke") < seen.index("fill") else "normal"


def _split_svg_ws(s: str) -> list[str]:
    out: list[str] = []
    cur: list[str] = []
    for ch in s:
        if ch in _SVG_WS:
            if cur:
                out.append("".join(cur))
                cur = []
        else:
            cur.append(ch)
    if cur:
        out.append("".join(cur))
    return out


def _collect_css_style_sheets(
    root: ET.Element, root_vw: float = 0.0, root_vh: float = 0.0
) -> list[tuple[str, int | None]]:
    root_ns = _element_ns_uri(root.tag)
    sheets: list[tuple[str, int | None]] = []
    stack: list[tuple[ET.Element, int | None]] = [(root, None)]
    nid_counter = 0
    while stack:
        node, parent_nid = stack.pop()
        cur_nid = nid_counter
        nid_counter += 1
        # A page's own `<style>` counts in a drawing too, as in a browser.
        if _strip_ns(node.tag) == "style" and _element_ns_uri(node.tag) in (root_ns, _SVG_NS, _XHTML_NS):
            st_type = node.attrib.get("type")
            type_ok = (st_type is None or st_type == "" or _ascii_lower(st_type) == "text/css")
            st_media = node.attrib.get("media")
            media_ok = (st_media is None or not _trim_svg_ws(st_media) or _eval_css_media_query_list(st_media, root_vw, root_vh))
            if type_ok and media_ok:
                sheets.append(("".join(node.itertext()), parent_nid))
        for child in reversed(list(node)):
            stack.append((child, cur_nid))
    return sheets


_CSS_USE_DATA_ATTR = "_css_use_id"
_CSS_USE_ENV_ATTR = "_css_use_env"
_CSS_USE_VARS_ATTR = "_css_use_vars"
_CSS_USE_ORIG_ATTR = "_css_use_orig"

_CSS_CTX_PSEUDOS = frozenset({
    "first-child", "last-child", "only-child",
    "first-of-type", "last-of-type", "only-of-type",
    "nth-of-type", "nth-last-of-type", "nth-child", "nth-last-child",
    "has", "lang",
})


def _css_rule_is_context_dependent(steps: list[dict], scope_chain: tuple) -> bool:
    """Whether a stylesheet rule can match differently inside a `<use>` shadow
    tree than in the light DOM (combinators, `@scope`, structural/sibling/lang
    pseudos, or nested selectors inside `:is`/`:not`/`:where`). A lone `:root`
    rule only matches the document `<svg>` (never a `<use>` target) and is not
    context-dependent on shadow copies."""
    if scope_chain or len(steps) > 1:
        return True
    stack = [steps[0]]
    seen: set[int] = set()  # a nested rule holds the selector around it once for each `&`, so what is shared is read once
    while stack:
        st = stack.pop()
        for ps in st["pseudos"]:
            kind = ps[0]
            if kind in _CSS_CTX_PSEUDOS:
                return True
            if kind in ("not", "is") and id(ps[1]) not in seen:
                seen.add(id(ps[1]))
                for arm in ps[1]:
                    if len(arm) > 1:
                        return True
                    if arm:
                        stack.append(arm[0])
    return False


def _css_rule_has_lang(steps: list[dict], scope_chain: tuple) -> bool:
    """Whether a stylesheet rule uses `:lang(...)` anywhere in its steps or
    `@scope` bounds."""
    stack: list[dict] = list(steps)
    for _imp, start_arms, end_arms in scope_chain:
        for arms in (start_arms, end_arms):
            if arms:
                for arm in arms:
                    stack.extend(arm)
    seen: set[int] = set()  # what is shared is read once, as above
    while stack:
        st = stack.pop()
        for ps in st["pseudos"]:
            kind = ps[0]
            if kind == "lang":
                return True
            if kind in ("not", "is"):
                if id(ps[1]) in seen:
                    continue
                seen.add(id(ps[1]))
                for arm in ps[1]:
                    stack.extend(arm)
            elif kind == "has":
                for _lead, arm in ps[1]:
                    stack.extend(arm)
            elif kind in ("nth-child", "nth-last-child") and ps[3]:
                for arm in ps[3]:
                    stack.extend(arm)
    return False


def _css_apply_node_style(
    node: ET.Element,
    tag: str,
    geom_tag: str,
    is_root_node: bool,
    dom: list[dict],
    nid: int,
    css_cache: dict,
    rules_by_tag: dict[str, list[tuple]],
    universal_rules: list[tuple],
    has_active_rules: bool,
    parent_geom: dict[str, str],
    parent_font: float,
    parent_custom,
    root_font_ref: list[float],
    root_vp_ref: list[float],
    prop_defs: dict[str, tuple[str, bool, str | None]],
    prop_initials: dict[str, str],
    non_inheriting: frozenset[str],
    max_layer_rank: int,
    eval_rolling,
    ctx_orders: set[int] | None = None,
    record_vars: bool = False,
    include_unread_css: bool = False,
) -> tuple[dict[str, str], float, object, list[tuple[int, int]], list[tuple[str, str]], dict[str, list[tuple]], list[tuple[str, str | None, list[tuple]]]]:
    """Evaluate stylesheet rules, inline `style`, custom properties, `var()`,
    and geometry on one element; shared by `_apply_css_only` and
    `_reapply_css_shadow_trees`."""
    if "mask" in node.attrib and "mask-mode" not in node.attrib:
        attr_mm = _mask_shorthand_mode(node.attrib["mask"])
        if attr_mm is not None:
            node.attrib["mask-mode"] = attr_mm
    if "text-decoration" in node.attrib:
        td_parts = _parse_css_text_decoration_parts(node.attrib["text-decoration"], False)
        if td_parts is not None:
            if td_parts[1] is not None and "text-decoration-style" not in node.attrib:
                node.attrib["text-decoration-style"] = td_parts[1]
            if td_parts[2] is not None and "text-decoration-thickness" not in node.attrib:
                node.attrib["text-decoration-thickness"] = td_parts[2]
    raw_style = node.attrib.get("style")
    winners: dict[str, tuple[tuple[int, int, int, int, int, int], str]] = {}
    candidates: dict[str, list[tuple[tuple[int, int, int, int, int, int], str, bool]]] = {}
    custom_cands: dict[str, list[tuple[tuple[int, int, int, int, int, int], str]]] = {}
    ctx_matches: list[tuple[int, int]] = []

    if has_active_rules:
        tag_bucket = rules_by_tag.get(tag)
        buckets = (tag_bucket, universal_rules) if tag_bucket else (universal_rules,)
        for bucket in buckets:
            for steps, weight, pre_decls, r_order, scope_chain in bucket:
                if scope_chain:
                    prox = _css_match_scoped_rule(steps, scope_chain, dom, nid, css_cache)
                    if prox is None:
                        continue
                    neg_prox = 1_000_000_000 - prox
                else:
                    if not _css_selects_dom(steps, dom, nid, None, css_cache):
                        continue
                    neg_prox = 0
                if ctx_orders is not None and r_order in ctx_orders:
                    ctx_matches.append((r_order, prox if scope_chain else -1))
                for dest, norm, tier, l_key, idx, needs_pg, is_custom, is_var in pre_decls:
                    key = (tier, l_key, weight, neg_prox, r_order, idx)
                    if is_custom:
                        custom_cands.setdefault(dest, []).append((key, norm))
                    else:
                        val_use = _resolve_css_geometry_value(dest, norm, parent_geom) if needs_pg else norm
                        if val_use is not None:
                            candidates.setdefault(dest, []).append((key, val_use, is_var))

    if raw_style is not None:
        if _strip_ns(node.tag) == "text" and not _is_our_text_style(raw_style):
            node.attrib[_FOREIGN_TEXT_STYLE_ATTR] = "1"
        closed_style = _css_close_open_eof(_strip_css_comments(raw_style))
        for idx, (prop, val, important) in enumerate(_parse_css_declarations(closed_style, include_unread_css=include_unread_css)):
            for dest, norm, needs_pg, is_custom, is_var in _prenormalize_css_rule_decls(prop, val, include_unread_css=include_unread_css):
                key = (4 if important else 2, idx)
                if is_custom:
                    custom_cands.setdefault(dest, []).append((key, norm))
                else:
                    val_use = _resolve_css_geometry_value(dest, norm, parent_geom) if needs_pg else norm
                    if val_use is not None:
                        candidates.setdefault(dest, []).append((key, val_use, is_var))
        rem = _strip_presentation_from_style(closed_style)
        # A tspan that CSS hides keeps its `style`, empty: with `display` alone it
        # would read as the line end this app writes.
        if rem or (tag == "tspan" and not _is_our_tspan_style(raw_style)):
            node.attrib["style"] = rem
        else:
            node.attrib.pop("style", None)

    saved_rl_std: list[tuple[str, str | None, list[tuple]]] = []
    saved_pending: list[tuple[str, str]] = []

    own_resolved: dict[str, str | None] | None = (
        eval_rolling(custom_cands, parent_custom) if custom_cands else None
    )

    def my_custom_get(k: str) -> str | None:
        if own_resolved is not None and k in own_resolved:
            return own_resolved[k]
        return _css_env_inherited_or_initial(parent_custom, k, non_inheriting, prop_initials)

    def resolve_std_cands(prop: str, cands: list[tuple[tuple[int, int, int, int, int, int], str, bool]]) -> None:
        if record_vars and any(iv for _, _, iv in cands):
            saved_rl_std.append((prop, node.attrib.get(prop), cands))
        won = _css_pick_declared(prop, cands, max_layer_rank, my_custom_get, parent_geom)
        if won is not None:
            winners[won[1]] = (won[0], won[2])

    # Resolve `font-size` first so registered `<length>` custom properties declared on
    # this element compute font-relative lengths against this element's computed font-size.
    fs_cands = candidates.pop("font-size", None)
    if fs_cands is not None:
        resolve_std_cands("font-size", fs_cands)
    if "font-size" not in winners and "font-size" in node.attrib:
        attr_fs = _strip_css_comments(node.attrib["font-size"])
        if _css_has_var(attr_fs):
            attr_fs = _css_close_open_eof(attr_fs)
            if _css_validate_var_syntax(attr_fs):
                if record_vars:
                    saved_pending.append(("font-size", attr_fs))
                node.attrib["font-size"] = _css_resolve_var_std("font-size", attr_fs, my_custom_get, parent_geom)[1]

    # Compute this element's font-size so font-relative geometry lengths and registered
    # `<length>` custom properties resolve against the declarer's font-size (Chrome 159).
    fs_raw = winners["font-size"][1] if "font-size" in winners else node.attrib.get("font-size")
    if fs_raw is not None and _ascii_lower(_trim_svg_ws(fs_raw)) not in _SETTLE_TAKES:
        fs_val = _settle_font_size(fs_raw, parent_font, root_font_ref[0], root_vp_ref[0], root_vp_ref[1])
        my_font = fs_val if fs_val is not None else parent_font
    else:
        my_font = parent_font
    if is_root_node:
        root_font_ref[0] = my_font

    # Absolutize font-relative `<length>` values on registered `@property` declarations
    # made on this element so children inherit the declarer's computed px length.
    _css_absolutize_own_lengths(own_resolved, prop_defs, my_font, root_font_ref[0], root_vp_ref[0], root_vp_ref[1])

    for dest, cands in candidates.items():
        resolve_std_cands(dest, cands)

    if include_unread_css and "font-variant" in node.attrib:
        raw_fv_attr = node.attrib["font-variant"]
        clean_fv_attr = _strip_css_comments(raw_fv_attr)
        if _css_has_var(clean_fv_attr):
            closed_fv_attr = _css_close_open_eof(clean_fv_attr)
            if _css_validate_var_syntax(closed_fv_attr):
                sub_fv = _css_substitute_vars(closed_fv_attr, my_custom_get)
                raw_fv_attr = sub_fv if sub_fv is not None else "unset"
        node.attrib["_u_font-variant-attr"] = raw_fv_attr

    # Resolve `var(...)` in SVG presentation / geometry attributes not overridden by CSS.
    # SVG `d="..."` attribute takes raw path data only, not CSS `var(...)` (Chrome 159).
    for attr_k in list(node.attrib.keys()):
        if attr_k == "d" or attr_k in winners or (attr_k not in _CSS_PRESENTATION_PROPERTIES and attr_k not in _CSS_GEOMETRY_PROPERTIES):
            continue
        attr_v = _strip_css_comments(node.attrib[attr_k])
        if not _css_has_var(attr_v):
            continue
        attr_v = _css_close_open_eof(attr_v)
        if not _css_validate_var_syntax(attr_v):
            continue
        if record_vars:
            saved_pending.append((attr_k, attr_v))
        out_prop, val = _css_resolve_var_std(attr_k, attr_v, my_custom_get, parent_geom)
        node.attrib[out_prop] = val

    # What an attribute says is handed down as what CSS says is. A drawing inside
    # the drawing hands down its place too, which CSS cannot move, and so does a symbol.
    my_geom = _css_node_hands_down_geom(
        node, geom_tag, is_root_node, my_font, root_font_ref[0], root_vp_ref[0], root_vp_ref[1]
    )

    for prop, (_, val) in winners.items():
        if prop in _CSS_GEOMETRY_PROPERTIES:
            my_geom[prop] = _css_handed_down_geom(
                prop, val, my_font, root_font_ref[0], root_vp_ref[0], root_vp_ref[1]
            )
        _css_write_prop_attr(node, geom_tag, is_root_node, prop, val)
    if is_root_node:
        rvw, rvh = _root_viewport_size(node.attrib, root_font_ref[0])
        root_vp_ref[0] = rvw
        root_vp_ref[1] = rvh

    for prop in ("display", "visibility", "mix-blend-mode", "isolation"):
        if prop in node.attrib:
            node.attrib[prop] = _ascii_lower(node.attrib[prop])

    my_custom_env = _css_push_custom_env(parent_custom, own_resolved, non_inheriting)
    return my_geom, my_font, my_custom_env, ctx_matches, saved_pending, custom_cands, saved_rl_std


_CSS_TRANSFORM_ATTRS: dict[str, str] = {
    "transform": _CSS_TRANSFORM_ATTR,
    "transform-origin": _CSS_TRANSFORM_ORIGIN_ATTR,
    "transform-box": _CSS_TRANSFORM_BOX_ATTR,
    "translate": _CSS_TRANSLATE_ATTR,
    "rotate": _CSS_ROTATE_ATTR,
    "scale": _CSS_SCALE_ATTR,
}


def _css_validate_std_prop(prop: str, value: str, parent_geom: dict[str, str]) -> tuple[str, str] | None:
    if prop.startswith("_u_"):
        t = _trim_svg_ws(value)
        if not t:
            return None
        lh_idx = _UNREAD_FV_LONGHAND_ATTR_INDEX.get(prop)
        if lh_idx is not None:
            low = _ascii_lower(t)
            if low in _CSS_WIDE_KEYWORDS or low == "revert-layer":
                return (prop, low)
            return (prop, low) if _unread_eval_fv_longhand(lh_idx, low) is not None else None
        if not _unread_is_valid_css_box_prop(prop[3:], t):
            return None
        return (prop, t)
    if prop in _CSS_GEOMETRY_PROPERTIES:
        norm = _resolve_css_geometry_value(prop, value, parent_geom)
        return (prop, norm) if norm is not None else None
    norm = _normalize_css_presentation_value(prop, value)
    return (prop, norm) if norm is not None else None


def _css_iacvt_value(prop: str) -> str:
    return _css_geometry_initial(prop) if prop in _CSS_GEOMETRY_PROPERTIES else "unset"


def _css_mask_mode_from_shorthand(sub: str | None) -> str | None:
    if sub is None:
        return None
    norm = _normalize_css_presentation_value("mask", sub, allow_css_wide=True, is_css=True)
    if norm is None:
        return None
    wk = _css_wide_keyword(norm)
    return wk if wk is not None else (_mask_shorthand_mode(norm) or "match-source")


def _css_td_part_from_shorthand(sub: str | None, part_idx: int, default: str) -> str | None:
    if sub is None:
        return None
    wk = _css_wide_keyword(sub)
    if wk is not None:
        return wk
    parsed = _parse_css_text_decoration_parts(sub, True)
    if parsed is None:
        return None
    return parsed[part_idx] or default


def _css_font_part_from_shorthand(prop: str, sub: str | None) -> str | None:
    if sub is None:
        return None
    expanded = _expand_css_font_shorthand(sub)
    if expanded is None:
        return None
    for lp, lv in expanded:
        if lp == prop:
            return lv
    wk = _css_wide_keyword(sub)
    lh_idx = _UNREAD_FV_LONGHAND_ATTR_INDEX.get(prop)
    if lh_idx is not None:
        if wk is not None:
            return wk
        fv_val = next((lv for lp, lv in expanded if lp == "font-variant"), "normal")
        return fv_val if lh_idx == 0 else "normal"
    if prop in ("font-size-adjust", "font-stretch", "_u_font-kerning", "_u_font-feature-settings", "_u_font-variation-settings"):
        if wk is not None:
            return wk
        if prop == "font-size-adjust":
            return "none"
        if prop == "font-stretch":
            return _css_font_shorthand_stretch(sub)
        if prop == "_u_font-kerning":
            return "auto"
        return "normal"
    return None


def _css_fs_part_from_shorthand(prop: str, sub: str | None) -> str | None:
    if sub is None:
        return None
    try:
        idx = _UNREAD_FS_LONGHAND_ATTRS.index(prop)
    except ValueError:
        return None
    wk = _css_wide_keyword(sub)
    if wk is not None:
        return wk
    parts = _unread_parse_font_synthesis(sub)
    return parts[idx] if parts is not None else None


def _css_fv_part_from_shorthand(prop: str, sub: str | None) -> str | None:
    if sub is None:
        return None
    lh_idx = _UNREAD_FV_LONGHAND_ATTR_INDEX.get(prop)
    if lh_idx is None:
        return None
    wk = _css_wide_keyword(sub)
    if wk is not None:
        return wk
    parts = _unread_parse_fv_shorthand(sub)
    if parts is None:
        return None
    return parts[lh_idx]


def _css_resolve_var_std(prop: str, raw_v: str, get_custom, parent_geom: dict[str, str]) -> tuple[str, str]:
    if raw_v.startswith(_CSS_FONT_VAR_PREFIX):
        sub = _css_substitute_vars(raw_v[len(_CSS_FONT_VAR_PREFIX):], get_custom)
        v = _css_font_part_from_shorthand(prop, sub)
        return (prop, v if v is not None else _css_iacvt_value(prop))
    if raw_v.startswith(_CSS_FV_VAR_PREFIX):
        sub = _css_substitute_vars(raw_v[len(_CSS_FV_VAR_PREFIX):], get_custom)
        v = _css_fv_part_from_shorthand(prop, sub)
        return (prop, v if v is not None else _css_iacvt_value(prop))
    if raw_v.startswith(_CSS_FS_VAR_PREFIX):
        sub = _css_substitute_vars(raw_v[len(_CSS_FS_VAR_PREFIX):], get_custom)
        v = _css_fs_part_from_shorthand(prop, sub)
        return (prop, v if v is not None else _css_iacvt_value(prop))
    if raw_v.startswith(_CSS_UNREAD_RESET_VAR_PREFIX):
        return (prop, "")
    if raw_v.startswith(_CSS_UNREAD_SH_VAR_PREFIX):
        sh_prop, raw_expr = raw_v[len(_CSS_UNREAD_SH_VAR_PREFIX):].split(":", 1)
        sub = _css_substitute_vars(raw_expr, get_custom)
        v = _css_unread_sh_part(sh_prop, prop, sub)
        return (prop, v if v is not None else _css_iacvt_value(prop))
    if raw_v.startswith(_CSS_MASK_VAR_PREFIX):
        sub = _css_substitute_vars(raw_v[len(_CSS_MASK_VAR_PREFIX):], get_custom)
        mm = _css_mask_mode_from_shorthand(sub)
        return (prop, mm if mm is not None else _css_iacvt_value(prop))
    if raw_v.startswith(_CSS_TD_STYLE_VAR_PREFIX):
        sub = _css_substitute_vars(raw_v[len(_CSS_TD_STYLE_VAR_PREFIX):], get_custom)
        v = _css_td_part_from_shorthand(sub, 1, "solid")
        return (prop, v if v is not None else _css_iacvt_value(prop))
    if raw_v.startswith(_CSS_TD_THICK_VAR_PREFIX):
        sub = _css_substitute_vars(raw_v[len(_CSS_TD_THICK_VAR_PREFIX):], get_custom)
        v = _css_td_part_from_shorthand(sub, 2, "auto")
        return (prop, v if v is not None else _css_iacvt_value(prop))
    if raw_v.startswith(_CSS_OVX_VAR_PREFIX):
        sub = _css_substitute_vars(raw_v[len(_CSS_OVX_VAR_PREFIX):], get_custom)
        v = _normalize_css_presentation_value("overflow-x", sub, allow_css_wide=True, is_css=True) if sub is not None else None
        return (prop, v if v is not None else _css_iacvt_value(prop))
    if raw_v.startswith(_CSS_FVC_VAR_PREFIX):
        sub = _css_substitute_vars(raw_v[len(_CSS_FVC_VAR_PREFIX):], get_custom)
        v = _normalize_css_presentation_value("font-variant-caps", sub, allow_css_wide=True, is_css=True) if sub is not None else None
        return (prop, v if v is not None else _css_iacvt_value(prop))
    if raw_v.startswith(_CSS_WSC_VAR_PREFIX):
        sub = _css_substitute_vars(raw_v[len(_CSS_WSC_VAR_PREFIX):], get_custom)
        v = _normalize_css_presentation_value("white-space-collapse", sub, allow_css_wide=True, is_css=True) if sub is not None else None
        return (prop, v if v is not None else _css_iacvt_value(prop))
    sub = _css_substitute_vars(raw_v, get_custom)
    res = _css_validate_std_prop(prop, sub, parent_geom) if sub is not None else None
    return res if res is not None else (prop, _css_iacvt_value(prop))


def _css_env_get_computed(env, k: str, non_inheriting: frozenset[str], prop_initials: dict[str, str]) -> str | None:
    cur = env
    while cur is not None:
        own = cur[1]
        if k in own:
            return own[k]
        if k in non_inheriting:
            return prop_initials.get(k)
        cur = cur[0]
    return prop_initials.get(k)


def _css_env_inherited_or_initial(parent_env, k: str, non_inheriting: frozenset[str], prop_initials: dict[str, str]) -> str | None:
    if k in non_inheriting:
        return prop_initials.get(k)
    return _css_env_get_computed(parent_env, k, non_inheriting, prop_initials)


def _css_push_custom_env(parent_custom, own_resolved: dict[str, str | None] | None, non_inheriting: frozenset[str]):
    """The layer an element hands its children: `(parent, own, depth, ends)`. `ends`
    says that `own` holds a name that does not inherit. Such a name ends at the next
    element, so one that says nothing itself still puts an empty layer over it."""
    if own_resolved is None:
        if parent_custom is None or not parent_custom[3]:
            return parent_custom
        own_resolved = {}
    ends = not non_inheriting.isdisjoint(own_resolved)
    p_depth = parent_custom[2] if parent_custom is not None else -1
    if p_depth >= 31:
        flat: dict[str, str | None] = {}
        chain = []
        cur = parent_custom
        while cur is not None:
            chain.append(cur[1])
            cur = cur[0]
        for layer_d in reversed(chain):
            for ck, cv in layer_d.items():
                if ck not in non_inheriting:
                    flat[ck] = cv
        flat.update(own_resolved)
        return (None, flat, 0, ends)
    return (parent_custom, own_resolved, p_depth + 1, ends)


class _CssDeclared:
    """One property's declarations on one element, strongest first, and what
    `revert-layer` has put out of them. A key is `(tier, layer, ...)`: tier 4 an
    important style, 3 an important rule, 2 a style, 1 a rule."""

    __slots__ = ("cands", "at", "max_layer_rank", "tiers_out", "layers_from")

    def __init__(self, cands: list[tuple], max_layer_rank: int) -> None:
        self.cands = sorted(cands, key=lambda item: item[0], reverse=True)
        self.at = 0
        self.max_layer_rank = max_layer_rank
        self.tiers_out: set[int] = set()
        self.layers_from = max_layer_rank + 1

    def standing(self) -> tuple | None:
        """The strongest declaration that is still in, or `None`."""
        while self.at < len(self.cands):
            tier, layer = self.cands[self.at][0][:2]
            if tier not in self.tiers_out and (tier != 1 or layer < self.layers_from):
                return self.cands[self.at]
            self.at += 1
        return None

    def roll_back(self) -> None:
        """Put out the layer of the standing one, its important and its plain
        declarations: a style is a layer of its own, above every rule."""
        tier, layer = self.cands[self.at][0][:2]
        self.at += 1
        if tier != 1:
            self.tiers_out.update((tier, 2))
        if tier == 3:
            layer = self.max_layer_rank - layer
        if tier in (1, 3):
            self.layers_from = min(self.layers_from, layer)


def _css_pick_declared(prop: str, cands: list[tuple], max_layer_rank: int, get_custom, parent_geom: dict[str, str]) -> tuple | None:
    """The declaration of a property that wins, `revert-layer` followed down the
    cascade, as `(key, name, value)`; `None` when every one is rolled back."""
    declared = _CssDeclared(cands, max_layer_rank)
    while (top := declared.standing()) is not None:
        key, value, is_var = top
        if is_var:
            if value.startswith(_CSS_FONT_VAR_PREFIX):
                sub = _css_substitute_vars(value[len(_CSS_FONT_VAR_PREFIX):], get_custom)
                if sub is None or _css_wide_keyword(sub) != "revert-layer":
                    v = _css_font_part_from_shorthand(prop, sub)
                    return (key, prop, v if v is not None else _css_iacvt_value(prop))
            elif value.startswith(_CSS_FV_VAR_PREFIX):
                sub = _css_substitute_vars(value[len(_CSS_FV_VAR_PREFIX):], get_custom)
                if sub is None or _css_wide_keyword(sub) != "revert-layer":
                    v = _css_fv_part_from_shorthand(prop, sub)
                    return (key, prop, v if v is not None else _css_iacvt_value(prop))
            elif value.startswith(_CSS_FS_VAR_PREFIX):
                sub = _css_substitute_vars(value[len(_CSS_FS_VAR_PREFIX):], get_custom)
                if sub is None or _css_wide_keyword(sub) != "revert-layer":
                    v = _css_fs_part_from_shorthand(prop, sub)
                    return (key, prop, v if v is not None else _css_iacvt_value(prop))
            elif value.startswith(_CSS_UNREAD_RESET_VAR_PREFIX):
                sub = _css_substitute_vars(value[len(_CSS_UNREAD_RESET_VAR_PREFIX):], get_custom)
                if sub is None or _css_wide_keyword(sub) != "revert-layer":
                    return (key, prop, "")
            elif value.startswith(_CSS_UNREAD_SH_VAR_PREFIX):
                sh_prop, raw_expr = value[len(_CSS_UNREAD_SH_VAR_PREFIX):].split(":", 1)
                sub = _css_substitute_vars(raw_expr, get_custom)
                if sub is None or _css_wide_keyword(sub) != "revert-layer":
                    v = _css_unread_sh_part(sh_prop, prop, sub)
                    return (key, prop, v if v is not None else _css_iacvt_value(prop))
            elif value.startswith(_CSS_MASK_VAR_PREFIX):
                sub = _css_substitute_vars(value[len(_CSS_MASK_VAR_PREFIX):], get_custom)
                if sub is None or _css_wide_keyword(sub) != "revert-layer":
                    mm = _css_mask_mode_from_shorthand(sub)
                    return (key, prop, mm if mm is not None else _css_iacvt_value(prop))
            elif value.startswith(_CSS_TD_STYLE_VAR_PREFIX):
                sub = _css_substitute_vars(value[len(_CSS_TD_STYLE_VAR_PREFIX):], get_custom)
                if sub is None or _css_wide_keyword(sub) != "revert-layer":
                    v = _css_td_part_from_shorthand(sub, 1, "solid")
                    return (key, prop, v if v is not None else _css_iacvt_value(prop))
            elif value.startswith(_CSS_TD_THICK_VAR_PREFIX):
                sub = _css_substitute_vars(value[len(_CSS_TD_THICK_VAR_PREFIX):], get_custom)
                if sub is None or _css_wide_keyword(sub) != "revert-layer":
                    v = _css_td_part_from_shorthand(sub, 2, "auto")
                    return (key, prop, v if v is not None else _css_iacvt_value(prop))
            elif value.startswith(_CSS_OVX_VAR_PREFIX):
                sub = _css_substitute_vars(value[len(_CSS_OVX_VAR_PREFIX):], get_custom)
                if sub is None or _css_wide_keyword(sub) != "revert-layer":
                    v = _normalize_css_presentation_value("overflow-x", sub, allow_css_wide=True, is_css=True) if sub is not None else None
                    return (key, prop, v if v is not None else _css_iacvt_value(prop))
            elif value.startswith(_CSS_FVC_VAR_PREFIX):
                sub = _css_substitute_vars(value[len(_CSS_FVC_VAR_PREFIX):], get_custom)
                if sub is None or _css_wide_keyword(sub) != "revert-layer":
                    v = _normalize_css_presentation_value("font-variant-caps", sub, allow_css_wide=True, is_css=True) if sub is not None else None
                    return (key, prop, v if v is not None else _css_iacvt_value(prop))
            elif value.startswith(_CSS_WSC_VAR_PREFIX):
                sub = _css_substitute_vars(value[len(_CSS_WSC_VAR_PREFIX):], get_custom)
                if sub is None or _css_wide_keyword(sub) != "revert-layer":
                    v = _normalize_css_presentation_value("white-space-collapse", sub, allow_css_wide=True, is_css=True) if sub is not None else None
                    return (key, prop, v if v is not None else _css_iacvt_value(prop))
            else:
                value = _css_substitute_vars(value, get_custom)
                if value is None or _css_wide_keyword(value) != "revert-layer":
                    res = _css_validate_std_prop(prop, value, parent_geom) if value is not None else None
                    return (key, *(res if res is not None else (prop, _css_iacvt_value(prop))))
        elif value != "revert-layer":
            return (key, prop, value)
        declared.roll_back()
    return None


def _css_eval_custom_props(
    names: list[str],
    raw_vals: list[str],
    parent_custom,
    prop_defs: dict[str, tuple[str, bool, str | None]],
    prop_initials: dict[str, str],
    non_inheriting: frozenset[str],
    declared: list[_CssDeclared],
) -> dict[str, str | None]:
    """Compute an element's own custom properties iteratively via demand-driven Tarjan SCC.
    With `declared` (one for each name), a property that comes out as `revert-layer` takes its
    next declaration down the cascade and is asked again, before any other that names it."""
    v_count = len(names)
    idx_of = {nm: idx for idx, nm in enumerate(names)}
    wide_kws: list[str | None] = [_css_wide_keyword(rv) for rv in raw_vals]
    has_subst: list[bool] = [_css_has_var(rv) for rv in raw_vals]
    own_resolved: dict[str, str | None] = {}

    def lookup_dep(k: str) -> str | None:
        if k in own_resolved:
            return own_resolved[k]
        return _css_env_inherited_or_initial(parent_custom, k, non_inheriting, prop_initials)

    def node_spans(u: int) -> list[tuple[int, int, int]]:
        return [(0, len(raw_vals[u]), 0)] if has_subst[u] else []

    def eval_acyclic_node(u: int) -> bool:
        """Settle one property; `False` when it rolled back and has another declaration to ask."""
        cname = names[u]
        raw_v = raw_vals[u]
        wk = wide_kws[u]
        pdef = prop_defs.get(cname)
        sub = _css_substitute_vars(raw_v, lookup_dep) if has_subst[u] else None
        if sub is not None:
            wk = _css_wide_keyword(sub)
            raw_v = sub
        if wk == "revert-layer":
            declared[u].roll_back()
            below = declared[u].standing()
            if below is not None:
                raw_vals[u] = below[1]
                wide_kws[u] = _css_wide_keyword(below[1])
                has_subst[u] = _css_has_var(below[1])
                return False
        if wk == "initial":
            out_v = pdef[2] if pdef is not None else None
        elif wk == "inherit":
            out_v = _css_env_get_computed(parent_custom, cname, non_inheriting, prop_initials)
        elif wk in ("unset", "revert", "revert-layer"):
            out_v = _css_env_inherited_or_initial(parent_custom, cname, non_inheriting, prop_initials)
        elif has_subst[u] and sub is None:
            out_v = None if (pdef is None or pdef[0] == "*") else _css_env_inherited_or_initial(parent_custom, cname, non_inheriting, prop_initials)
        elif pdef is not None and not _css_property_value_matches_syntax(raw_v, pdef[0]):
            out_v = _css_env_inherited_or_initial(parent_custom, cname, non_inheriting, prop_initials)
        else:
            out_v = raw_v
        own_resolved[cname] = out_v
        return True

    index_arr = [-1] * v_count
    lowlink = [0] * v_count
    on_stack = [False] * v_count
    self_loop = [False] * v_count
    t_stack: list[int] = []
    next_index = 0

    for start_u in range(v_count):
        if index_arr[start_u] != -1:
            continue
        index_arr[start_u] = next_index
        lowlink[start_u] = next_index
        next_index += 1
        t_stack.append(start_u)
        on_stack[start_u] = True
        call_st: list = [[start_u, node_spans(start_u), None]]
        while call_st:
            frame = call_st[-1]
            u = frame[0]
            spans = frame[1]
            waiting = frame[2]
            if waiting is not None:
                frame[2] = None
                w, fb_lo, fb_hi, fb_depth = waiting
                if lowlink[w] < lowlink[u]:
                    lowlink[u] = lowlink[w]
                if fb_lo is not None and not on_stack[w] and own_resolved.get(names[w]) is None:
                    spans.append((fb_lo, fb_hi, fb_depth))
            pushed_child = False
            rv = raw_vals[u]
            while spans and not pushed_child:
                lo, hi, cur_depth = spans.pop()
                if cur_depth > 64:
                    continue
                hit = _css_find_subst_open(rv, lo, hi)
                if hit is None:
                    continue
                _, lparen, kind = hit
                close_p = _find_css_matching_paren(rv, lparen)
                spans.append((close_p + 1, hi, cur_depth))
                inner_lo = lparen + 1
                if kind == "var":
                    comma = _css_find_top_level_comma(rv, inner_lo, close_p)
                    raw_name = rv[inner_lo:comma] if comma is not None else rv[inner_lo:close_p]
                    fb_lo = comma + 1 if comma is not None else None
                    dep = _css_is_valid_custom_prop_name(raw_name)
                    w = idx_of.get(dep)
                    if w is not None:
                        if w == u:
                            self_loop[u] = True
                        elif index_arr[w] == -1:
                            index_arr[w] = next_index
                            lowlink[w] = next_index
                            next_index += 1
                            t_stack.append(w)
                            on_stack[w] = True
                            frame[2] = (w, fb_lo, close_p, cur_depth + 1)
                            call_st.append([w, node_spans(w), None])
                            pushed_child = True
                        elif on_stack[w]:
                            if index_arr[w] < lowlink[u]:
                                lowlink[u] = index_arr[w]
                        elif fb_lo is not None and own_resolved.get(names[w]) is None:
                            spans.append((fb_lo, close_p, cur_depth + 1))
                    elif fb_lo is not None and _css_env_inherited_or_initial(parent_custom, dep, non_inheriting, prop_initials) is None:
                        spans.append((fb_lo, close_p, cur_depth + 1))
                elif kind == "env":
                    comma = _css_find_top_level_comma(rv, inner_lo, close_p)
                    if comma is not None:
                        spans.append((comma + 1, close_p, cur_depth + 1))
            if not pushed_child:
                call_st.pop()
                if lowlink[u] == index_arr[u]:
                    comp: list[int] = []
                    while True:
                        w = t_stack.pop()
                        on_stack[w] = False
                        comp.append(w)
                        if w == u:
                            break
                    if len(comp) > 1 or self_loop[u]:
                        for cu in comp:
                            cname = names[cu]
                            pdef = prop_defs.get(cname)
                            if pdef is not None and pdef[0] != "*":
                                own_resolved[cname] = _css_env_inherited_or_initial(parent_custom, cname, non_inheriting, prop_initials)
                            else:
                                own_resolved[cname] = None
                    elif not eval_acyclic_node(u):
                        lowlink[u] = index_arr[u]
                        t_stack.append(u)
                        on_stack[u] = True
                        call_st.append([u, node_spans(u), None])
    return own_resolved


def _css_absolutize_rel_units_in_expr(s: str, my_font: float, root_font: float) -> str:
    n = len(s)
    out: list[str] = []
    i = 0
    while i < n:
        ch = s[i]
        if ("0" <= ch <= "9") or (ch == "." and i + 1 < n and "0" <= s[i + 1] <= "9"):
            num_start = i
            while i < n and (("0" <= s[i] <= "9") or s[i] == "."):
                i += 1
            if i < n and s[i] in ("e", "E"):
                j = i + 1
                if j < n and s[j] in ("+", "-"):
                    j += 1
                if j < n and "0" <= s[j] <= "9":
                    i = j
                    while i < n and "0" <= s[i] <= "9":
                        i += 1
            u_start = i
            while i < n and (("A" <= s[i] <= "Z") or ("a" <= s[i] <= "z")):
                i += 1
            unit = _ascii_lower(s[u_start:i])
            if unit == "em":
                mult: float | None = my_font
            elif unit == "rem":
                mult = root_font
            elif unit in ("ex", "ch"):
                mult = 0.5 * my_font
            else:
                mult = None
            if mult is not None:
                v = _parse_svg_number_strict(s[num_start:u_start])
                if v is not None:
                    out.append(f"{_fmt_full(v * mult)}px")
                    continue
            out.append(s[num_start:i])
        else:
            out.append(ch)
            i += 1
    return "".join(out)


def _css_absolutize_single_length(
    s: str, is_len_pct: bool, my_font: float, root_font: float, root_vw: float, root_vh: float
) -> str | None:
    if not _css_has_relative_length_unit(s):
        return None
    if _css_property_atom_matches(s, "<length>", False):
        px = _flatten_svg_length_px(s, math.nan, my_font, root_font, root_vw, root_vh)
        if px is not None:
            return f"{_fmt_full(px)}px"
    if is_len_pct and _css_property_atom_matches(s, "<length-percentage>", False):
        return _css_absolutize_rel_units_in_expr(s, my_font, root_font)
    return None


def _css_absolutize_own_lengths(
    own_resolved: dict[str, str | None] | None,
    prop_defs: dict[str, tuple[str, bool, str | None]],
    my_font: float, root_font: float, root_vw: float, root_vh: float,
) -> None:
    if not own_resolved:
        return
    for cname, cval in list(own_resolved.items()):
        if cval is not None:
            pdef = prop_defs.get(cname)
            if pdef is None:
                continue
            syn = pdef[0]
            s = _trim_svg_ws(cval)
            matched = _css_property_matching_alt(s, syn, False)
            if matched is None:
                continue
            if matched in ("<length>", "<length-percentage>"):
                rep = _css_absolutize_single_length(
                    s, matched == "<length-percentage>", my_font, root_font, root_vw, root_vh
                )
                if rep is not None:
                    own_resolved[cname] = rep
            elif matched in ("<length>+", "<length-percentage>+") and _css_has_relative_length_unit(s):
                is_lp = matched == "<length-percentage>+"
                parts = _split_css_top_level_ws(s)
                changed = False
                out_p: list[str] = []
                for p in parts:
                    rep = _css_absolutize_single_length(p, is_lp, my_font, root_font, root_vw, root_vh)
                    if rep is not None:
                        out_p.append(rep)
                        changed = True
                    else:
                        out_p.append(p)
                if changed:
                    own_resolved[cname] = " ".join(out_p)
            elif matched in ("<length>#", "<length-percentage>#") and _css_has_relative_length_unit(s):
                is_lp = matched == "<length-percentage>#"
                parts = _split_css_selector_list(s)
                changed = False
                out_p = []
                for p in parts:
                    tp = _trim_svg_ws(p)
                    rep = _css_absolutize_single_length(tp, is_lp, my_font, root_font, root_vw, root_vh)
                    if rep is not None:
                        out_p.append(rep)
                        changed = True
                    else:
                        out_p.append(tp)
                if changed:
                    own_resolved[cname] = ", ".join(out_p)
            else:
                ci = _css_canonicalize_int_for_alt(s, matched)
                if ci is not None:
                    own_resolved[cname] = ci


def _css_write_prop_attr(node: ET.Element, tag: str, is_root_node: bool, prop: str, val: str) -> None:
    mapped = _CSS_TRANSFORM_ATTRS.get(prop)
    if mapped is not None:
        node.attrib[mapped] = val
    elif prop in _CSS_GEOMETRY_PROPERTIES:
        if _css_geometry_applies(tag, prop, is_root_node):
            if prop in ("rx", "ry") and _ascii_lower(_trim_svg_ws(val)) == "auto":
                node.attrib.pop(prop, None)
            else:
                node.attrib[prop] = val
    else:
        node.attrib[prop] = val


def _css_handed_down_geom(prop: str, val: str, my_font: float, root_font: float, root_vw: float, root_vh: float) -> str:
    if any(u in _ascii_lower(val) for u in ("em", "ex", "ch")):
        px = _flatten_svg_length_px(
            val, math.nan, my_font, root_font, root_vw, root_vh,
            clamp_non_neg=prop in ("width", "height", "r", "rx", "ry"),
        )
        if px is not None:
            return repr(px)
    return val


def _css_node_hands_down_geom(
    node: ET.Element, tag: str, is_root_node: bool,
    my_font: float, root_font: float, root_vw: float, root_vh: float,
) -> dict[str, str]:
    geom: dict[str, str] = {}
    for gprop in _CSS_GEOMETRY_PROPERTIES:
        applies = _css_geometry_applies(tag, gprop, is_root_node) or (tag in ("svg", "symbol") and gprop in ("x", "y"))
        if applies and gprop in node.attrib:
            geom[gprop] = _css_handed_down_geom(gprop, node.attrib[gprop], my_font, root_font, root_vw, root_vh)
    return geom


def _prenormalize_css_rule_decls(prop: str, value: str, include_unread_css: bool = False) -> list[tuple[str, str, bool, bool, bool]]:
    """Validate and normalize one stylesheet/inline declaration once per rule,
    expanding the CSS `font` shorthand into its six longhands."""
    if prop == "font":
        if _css_has_var(value):
            if not _css_validate_var_syntax(value):
                return []
            out_f = [(p, _CSS_FONT_VAR_PREFIX + value, False, False, True) for p in _CSS_FONT_LONGHANDS]
            if include_unread_css:
                out_f.extend((lp, _CSS_FONT_VAR_PREFIX + value, False, False, True) for lp in _UNREAD_FV_LONGHAND_ATTRS)
                out_f.extend((lp, _CSS_FONT_VAR_PREFIX + value, False, False, True) for lp in _UNREAD_FONT_EXTRA_ATTRS)
            return out_f
        vlow = _ascii_lower(_trim_svg_ws(value))
        if vlow == "revert-layer":
            out_f = [(p, "revert-layer", False, False, False) for p in _CSS_FONT_LONGHANDS]
            if include_unread_css:
                out_f.extend((lp, "revert-layer", False, False, False) for lp in _UNREAD_FV_LONGHAND_ATTRS)
                out_f.extend((lp, "revert-layer", False, False, False) for lp in _UNREAD_FONT_EXTRA_ATTRS)
            return out_f
        expanded = _expand_css_font_shorthand(value)
        if expanded is None:
            return []
        out_f = [(p, v, False, False, False) for p, v in expanded]
        if include_unread_css:
            if vlow in _CSS_WIDE_KEYWORDS:
                out_f.extend((lp, vlow, False, False, False) for lp in _UNREAD_FV_LONGHAND_ATTRS)
                out_f.extend((lp, vlow, False, False, False) for lp in _UNREAD_FONT_EXTRA_ATTRS)
            else:
                fv_val = next((v for p, v in expanded if p == "font-variant"), "normal")
                out_f.append(("_u_font-variant-caps", fv_val, False, False, False))
                for lp in _UNREAD_FV_LONGHAND_ATTRS[1:]:
                    out_f.append((lp, "normal", False, False, False))
                out_f.append(("font-size-adjust", "none", False, False, False))
                out_f.append(("font-stretch", _css_font_shorthand_stretch(value), False, False, False))
                out_f.append(("_u_font-kerning", "auto", False, False, False))
                out_f.append(("_u_font-feature-settings", "normal", False, False, False))
                out_f.append(("_u_font-variation-settings", "normal", False, False, False))
        return out_f
    if prop == "mask":
        if _css_has_var(value):
            if not _css_validate_var_syntax(value):
                return []
            out_m: list[tuple[str, str, bool, bool, bool]] = [
                ("mask", value, False, False, True),
                ("mask-mode", _CSS_MASK_VAR_PREFIX + value, False, False, True),
            ]
            if include_unread_css:
                out_m.append(("_u_-webkit-mask", _CSS_UNREAD_RESET_VAR_PREFIX + value, False, False, True))
                out_m.append(("mask-image", _CSS_UNREAD_RESET_VAR_PREFIX + value, False, False, True))
            return out_m
        vlow = _ascii_lower(_trim_svg_ws(value))
        if vlow == "revert-layer":
            out_m = [
                ("mask", "revert-layer", False, False, False),
                ("mask-mode", "revert-layer", False, False, False),
            ]
            if include_unread_css:
                out_m.append(("_u_-webkit-mask", "revert-layer", False, False, False))
                out_m.append(("mask-image", "revert-layer", False, False, False))
            return out_m
        norm = _normalize_css_presentation_value(prop, value, allow_css_wide=True, is_css=True)
        if norm is None:
            return []
        mm = norm if _ascii_lower(norm) in _CSS_WIDE_KEYWORDS else (_mask_shorthand_mode(norm) or "match-source")
        out_m = [("mask", norm, False, False, False), ("mask-mode", mm, False, False, False)]
        if include_unread_css:
            out_m.append(("_u_-webkit-mask", "", False, False, False))
            out_m.append(("mask-image", "", False, False, False))
        return out_m
    if prop == "text-decoration":
        if _css_has_var(value):
            if not _css_validate_var_syntax(value):
                return []
            return [
                ("text-decoration", value, False, False, True),
                ("text-decoration-style", _CSS_TD_STYLE_VAR_PREFIX + value, False, False, True),
                ("text-decoration-thickness", _CSS_TD_THICK_VAR_PREFIX + value, False, False, True),
            ]
        vlow = _ascii_lower(_trim_svg_ws(value))
        if vlow == "revert-layer":
            return [
                ("text-decoration", "revert-layer", False, False, False),
                ("text-decoration-style", "revert-layer", False, False, False),
                ("text-decoration-thickness", "revert-layer", False, False, False),
            ]
        if vlow in _CSS_WIDE_KEYWORDS:
            return [
                ("text-decoration", vlow, False, False, False),
                ("text-decoration-style", vlow, False, False, False),
                ("text-decoration-thickness", vlow, False, False, False),
            ]
        td_parts = _parse_css_text_decoration_parts(value, True)
        if td_parts is None:
            return []
        return [
            ("text-decoration", td_parts[0], False, False, False),
            ("text-decoration-style", td_parts[1] or "solid", False, False, False),
            ("text-decoration-thickness", td_parts[2] or "auto", False, False, False),
        ]
    if prop.startswith("--"):
        return [(prop, value, False, True, False)]
    if prop in ("overflow-x", "overflow-inline"):
        if _css_has_var(value):
            if not _css_validate_var_syntax(value):
                return []
            return [("overflow", _CSS_OVX_VAR_PREFIX + value, False, False, True)]
        vlow = _ascii_lower(_trim_svg_ws(value))
        if vlow == "revert-layer":
            return [("overflow", "revert-layer", False, False, False)]
        norm = _normalize_css_presentation_value(prop, value, allow_css_wide=True, is_css=True)
        return [("overflow", norm, False, False, False)] if norm is not None else []
    if prop == "white-space-collapse":
        if _css_has_var(value):
            if not _css_validate_var_syntax(value):
                return []
            return [("white-space", _CSS_WSC_VAR_PREFIX + value, False, False, True)]
        vlow = _ascii_lower(_trim_svg_ws(value))
        if vlow == "revert-layer":
            return [("white-space", "revert-layer", False, False, False)]
        norm = _normalize_css_presentation_value(prop, value, allow_css_wide=True, is_css=True)
        return [("white-space", norm, False, False, False)] if norm is not None else []
    if prop == "font-variant-caps":
        out_fvc: list[tuple[str, str, bool, bool, bool]] = []
        if _css_has_var(value):
            if not _css_validate_var_syntax(value):
                return []
            out_fvc.append(("font-variant", _CSS_FVC_VAR_PREFIX + value, False, False, True))
            if include_unread_css:
                out_fvc.append(("_u_font-variant-caps", value, False, False, True))
            return out_fvc
        vlow = _ascii_lower(_trim_svg_ws(value))
        if vlow == "revert-layer":
            out_fvc.append(("font-variant", "revert-layer", False, False, False))
            if include_unread_css:
                out_fvc.append(("_u_font-variant-caps", "revert-layer", False, False, False))
            return out_fvc
        norm = _normalize_css_presentation_value(prop, value, allow_css_wide=True, is_css=True)
        if norm is not None:
            out_fvc.append(("font-variant", norm, False, False, False))
            if include_unread_css:
                out_fvc.append(("_u_font-variant-caps", vlow, False, False, False))
        return out_fvc
    if include_unread_css and prop == "-webkit-writing-mode":
        if _css_has_var(value):
            if not _css_validate_var_syntax(value):
                return []
            return [("writing-mode", value, False, False, True)]
        vlow = _ascii_lower(_trim_svg_ws(value))
        if vlow == "revert-layer":
            return [("writing-mode", "revert-layer", False, False, False)]
        norm = _normalize_css_presentation_value("writing-mode", value, allow_css_wide=True, is_css=True)
        return [("writing-mode", norm, False, False, False)] if norm is not None else []
    if include_unread_css and prop == "font-width":
        if _css_has_var(value):
            if not _css_validate_var_syntax(value):
                return []
            return [("font-stretch", value, False, False, True)]
        vlow = _ascii_lower(_trim_svg_ws(value))
        if vlow == "revert-layer":
            return [("font-stretch", "revert-layer", False, False, False)]
        norm = _normalize_css_presentation_value("font-stretch", value, allow_css_wide=True, is_css=True)
        return [("font-stretch", norm, False, False, False)] if norm is not None else []
    if include_unread_css and prop == "font-synthesis":
        if _css_has_var(value):
            if not _css_validate_var_syntax(value):
                return []
            out_fs: list[tuple[str, str, bool, bool, bool]] = [("_u_font-synthesis", _CSS_UNREAD_RESET_VAR_PREFIX + value, False, False, True)]
            out_fs.extend((lp, _CSS_FS_VAR_PREFIX + value, False, False, True) for lp in _UNREAD_FS_LONGHAND_ATTRS)
            return out_fs
        vlow = _ascii_lower(_trim_svg_ws(value))
        if vlow == "revert-layer" or vlow in _CSS_WIDE_KEYWORDS:
            out_fs = [("_u_font-synthesis", vlow, False, False, False)]
            out_fs.extend((lp, vlow, False, False, False) for lp in _UNREAD_FS_LONGHAND_ATTRS)
            return out_fs
        fs_parts = _unread_parse_font_synthesis(value)
        if fs_parts is None:
            return []
        out_fs = [("_u_font-synthesis", "", False, False, False)]
        for lp, part in zip(_UNREAD_FS_LONGHAND_ATTRS, fs_parts):
            out_fs.append((lp, part, False, False, False))
        return out_fs
    if include_unread_css and prop == "font-variant":
        if _css_has_var(value):
            if not _css_validate_var_syntax(value):
                return []
            out_fv = [("font-variant", value, False, False, True)]
            out_fv.extend((lp, _CSS_FV_VAR_PREFIX + value, False, False, True) for lp in _UNREAD_FV_LONGHAND_ATTRS)
            return out_fv
        vlow = _ascii_lower(_trim_svg_ws(value))
        if vlow == "revert-layer" or vlow in _CSS_WIDE_KEYWORDS:
            out_fv = [("font-variant", vlow, False, False, False)]
            out_fv.extend((lp, vlow, False, False, False) for lp in _UNREAD_FV_LONGHAND_ATTRS)
            return out_fv
        fv_parts = _unread_parse_fv_shorthand(value)
        if fv_parts is None:
            return []
        out_fv = []
        norm_fv = _normalize_css_presentation_value("font-variant", value, allow_css_wide=True, is_css=True)
        if norm_fv is not None:
            out_fv.append(("font-variant", norm_fv, False, False, False))
        for lp, part in zip(_UNREAD_FV_LONGHAND_ATTRS, fv_parts):
            out_fv.append((lp, part, False, False, False))
        return out_fv
    if include_unread_css and prop in _UNREAD_FV_LONGHAND_INDEX:
        lh_idx = _UNREAD_FV_LONGHAND_INDEX[prop]
        dest_u = "_u_" + prop
        if _css_has_var(value):
            if not _css_validate_var_syntax(value):
                return []
            return [(dest_u, value, False, False, True)]
        vlow = _ascii_lower(_trim_svg_ws(value))
        if not vlow:
            return []
        if vlow == "revert-layer" or vlow in _CSS_WIDE_KEYWORDS:
            return [(dest_u, vlow, False, False, False)]
        if _unread_eval_fv_longhand(lh_idx, vlow) is None:
            return []
        return [(dest_u, vlow, False, False, False)]
    if include_unread_css and prop in _UNREAD_BROWSER_CSS_ONLY_PROPS:
        is_wk_mask = prop in ("-webkit-mask", "-webkit-mask-image")
        dest_u = "_u_-webkit-mask" if is_wk_mask else ("_u_" + prop)
        covered = _unread_shorthand_covered(prop)
        if _css_has_var(value):
            if not _css_validate_var_syntax(value):
                return []
            if prop in _UNREAD_EXPANDED_SHORTHANDS:
                out_u: list[tuple[str, str, bool, bool, bool]] = [(dest_u, _CSS_UNREAD_RESET_VAR_PREFIX + value, False, False, True)]
                for lp in covered:
                    if lp in _UNREAD_INTERMEDIATE_SHORTHAND_ATTRS:
                        out_u.append((lp, _CSS_UNREAD_RESET_VAR_PREFIX + value, False, False, True))
                    else:
                        out_u.append((lp, f"{_CSS_UNREAD_SH_VAR_PREFIX}{prop}:{value}", False, False, True))
                return out_u
            out_u = [(dest_u, value, False, False, True)]
            if is_wk_mask:
                out_u.append(("mask-image", _CSS_UNREAD_RESET_VAR_PREFIX + value, False, False, True))
            for lp in covered:
                out_u.append((lp, _CSS_UNREAD_RESET_VAR_PREFIX + value, False, False, True))
            return out_u
        t_val = _trim_svg_ws(value)
        if not t_val:
            return []
        vlow = _ascii_lower(t_val)
        if vlow == "revert-layer":
            out_u = [(dest_u, "revert-layer", False, False, False)]
            if is_wk_mask:
                out_u.append(("mask-image", "revert-layer", False, False, False))
            for lp in covered:
                out_u.append((lp, "revert-layer", False, False, False))
            return out_u
        if not _unread_is_valid_css_box_prop(prop, t_val):
            return []
        if vlow in _CSS_WIDE_KEYWORDS:
            out_u = [(dest_u, vlow, False, False, False)]
            if is_wk_mask:
                out_u.append(("mask-image", "", False, False, False))
            for lp in covered:
                out_u.append((lp, vlow, False, False, False))
            return out_u
        if prop == "outline":
            parsed_ol = _unread_parse_line_shorthand(t_val, is_outline=True)
            if parsed_ol is None:
                return []
            return [
                ("_u_outline", "", False, False, False),
                ("_u_outline-style", parsed_ol[0], False, False, False),
                ("_u_outline-width", parsed_ol[1], False, False, False),
                ("_u_outline-color", parsed_ol[2], False, False, False),
            ]
        if prop == "padding":
            sides = _unread_box_4_sides(_split_css_top_level_ws(t_val))
            return [
                ("_u_padding", "", False, False, False),
                ("_u_padding-top", sides[0], False, False, False),
                ("_u_padding-right", sides[1], False, False, False),
                ("_u_padding-bottom", sides[2], False, False, False),
                ("_u_padding-left", sides[3], False, False, False),
            ]
        if prop == "border":
            parsed_b = _unread_parse_line_shorthand(t_val, is_outline=False)
            if parsed_b is None:
                return []
            out_u = [(lp, "", False, False, False) for lp in (
                "_u_border", "_u_border-top", "_u_border-right", "_u_border-bottom", "_u_border-left",
                "_u_border-style", "_u_border-width",
            )]
            for s in ("top", "right", "bottom", "left"):
                out_u.append((f"_u_border-{s}-style", parsed_b[0], False, False, False))
                out_u.append((f"_u_border-{s}-width", parsed_b[1], False, False, False))
            return out_u
        if prop in ("border-top", "border-right", "border-bottom", "border-left"):
            parsed_b = _unread_parse_line_shorthand(t_val, is_outline=False)
            if parsed_b is None:
                return []
            return [
                (dest_u, "", False, False, False),
                (dest_u + "-style", parsed_b[0], False, False, False),
                (dest_u + "-width", parsed_b[1], False, False, False),
            ]
        if prop == "border-style":
            sides = _unread_box_4_sides(_split_css_top_level_ws(vlow))
            return [
                ("_u_border-style", "", False, False, False),
                ("_u_border-top-style", sides[0], False, False, False),
                ("_u_border-right-style", sides[1], False, False, False),
                ("_u_border-bottom-style", sides[2], False, False, False),
                ("_u_border-left-style", sides[3], False, False, False),
            ]
        if prop == "border-width":
            sides = _unread_box_4_sides(_split_css_top_level_ws(t_val))
            return [
                ("_u_border-width", "", False, False, False),
                ("_u_border-top-width", sides[0], False, False, False),
                ("_u_border-right-width", sides[1], False, False, False),
                ("_u_border-bottom-width", sides[2], False, False, False),
                ("_u_border-left-width", sides[3], False, False, False),
            ]
        if prop == "background":
            parsed_bg = _unread_parse_background_shorthand(t_val)
            if parsed_bg is None:
                return []
            return [
                ("_u_background", "", False, False, False),
                ("_u_background-color", parsed_bg[0], False, False, False),
                ("_u_background-image", parsed_bg[1], False, False, False),
            ]
        if prop == "offset":
            parsed_op = _unread_parse_offset_shorthand(t_val)
            if parsed_op is None:
                return []
            return [
                ("_u_offset", "", False, False, False),
                ("_u_offset-path", parsed_op, False, False, False),
            ]
        out_u = [(dest_u, t_val, False, False, False)]
        if is_wk_mask:
            out_u.append(("mask-image", "", False, False, False))
        for lp in covered:
            out_u.append((lp, "", False, False, False))
        return out_u
    dest = "text-decoration" if prop == "text-decoration-line" else prop
    if _css_has_var(value):
        if not _css_validate_var_syntax(value):
            return []
        if include_unread_css and prop == "mask-image":
            return [(dest, value, False, False, True), ("_u_-webkit-mask", _CSS_UNREAD_RESET_VAR_PREFIX + value, False, False, True)]
        return [(dest, value, False, False, True)]
    vlow = _ascii_lower(_trim_svg_ws(value))
    if vlow == "revert-layer":
        if include_unread_css and prop == "mask-image":
            return [(dest, "revert-layer", False, False, False), ("_u_-webkit-mask", "revert-layer", False, False, False)]
        return [(dest, "revert-layer", False, False, False)]
    if prop in _CSS_GEOMETRY_PROPERTIES:
        if vlow == "inherit":
            return [(prop, value, True, False, False)]
        norm = _resolve_css_geometry_value(prop, value, None)
        return [(prop, norm, False, False, False)] if norm is not None else []
    norm = _normalize_css_presentation_value(prop, value, allow_css_wide=True, is_css=True)
    if norm is None:
        return []
    if include_unread_css and prop == "mask-image":
        return [(dest, norm, False, False, False), ("_u_-webkit-mask", "", False, False, False)]
    return [(dest, norm, False, False, False)]


def _apply_css_only(
    root: ET.Element,
    record_use_vars: bool = False,
    external_import_out: list[bool] | None = None,
    include_unread_css: bool = False,
    keyframes_out: set[str] | None = None,
) -> dict | None:
    """Apply `<style>` rules and inline `style` attributes iteratively,
    matching Rust `apply_css_only` and Swift `applyCssOnly` (Row 619).
    When `record_use_vars` is True and the document contains `<use>` elements
    plus custom properties/`var()`, returns a context for re-resolving opened
    `<use>` subtrees after `_open_uses` (Row 777)."""
    root_vp_ref: list[float] = list(_root_viewport_size(root.attrib, 16.0))
    layers = _CssLayerTree()
    rules: list[tuple[list[dict], int, list[tuple[str, str, bool]], int, int, tuple]] = []
    prop_defs_raw: list[tuple[str, str, bool, str | None, int, int]] = []
    import_state = [0, 0, 0, 0]
    order = 0
    for sheet, style_parent_nid in _collect_css_style_sheets(root, root_vp_ref[0], root_vp_ref[1]):
        if _trim_svg_ws(sheet):
            sheet_rules, order = _parse_css_stylesheet(
                sheet, order, layers=layers,
                root_vw=root_vp_ref[0], root_vh=root_vp_ref[1],
                style_parent_nid=style_parent_nid,
                prop_defs_raw=prop_defs_raw,
                import_state=import_state,
                include_unread_css=include_unread_css,
                keyframes_out=keyframes_out,
            )
            rules.extend(sheet_rules)
    if external_import_out is not None and import_state[3]:
        external_import_out.append(True)
    layer_ranks = layers.compute_ranks()
    max_layer_rank = layer_ranks[0] if layer_ranks else 0
    prop_defs: dict[str, tuple[str, bool, str | None]] = {}
    if prop_defs_raw:
        prop_best: dict[str, tuple[int, int]] = {}
        for pname, syntax, inherits, initial_val, lid, p_order in prop_defs_raw:
            pkey = (layer_ranks[lid], p_order)
            prev_k = prop_best.get(pname)
            if prev_k is None or pkey > prev_k:
                prop_best[pname] = pkey
                prop_defs[pname] = (syntax, inherits, initial_val)
    # Pre-normalize stylesheet declarations once per rule and bucket rules by
    # rightmost tag so nodes with unrelated tags skip non-matching rules.
    rules_by_tag: dict[str, list[tuple]] = {}
    universal_rules: list[tuple] = []
    ctx_rules_by_tag: dict[str, list[tuple]] = {}
    ctx_universal_rules: list[tuple] = []
    ctx_orders: set[int] = set()
    ctx_disp_orders: set[int] = set()
    has_lang_ctx = False
    has_active_rules = False
    for steps, weight, decls, r_order, lid, scope_chain in rules:
        l_rank = layer_ranks[lid]
        pre_decls: list[tuple[str, str, int, int, int, bool, bool, bool]] = []
        for idx, (prop, val, important) in enumerate(decls):
            for dest, norm, needs_pg, is_custom, is_var in _prenormalize_css_rule_decls(prop, val, include_unread_css=include_unread_css):
                if important:
                    tier = 3
                    l_key = max_layer_rank - l_rank
                else:
                    tier = 1
                    l_key = l_rank
                pre_decls.append((dest, norm, tier, l_key, idx, needs_pg, is_custom, is_var))
        if not pre_decls:
            continue
        has_active_rules = True
        entry = (steps, weight, pre_decls, r_order, scope_chain)
        last_tag = steps[-1]["tag"]
        if last_tag is not None:
            rules_by_tag.setdefault(last_tag, []).append(entry)
        else:
            universal_rules.append(entry)
        if _css_rule_is_context_dependent(steps, scope_chain):
            ctx_orders.add(r_order)
            if last_tag is not None:
                ctx_rules_by_tag.setdefault(last_tag, []).append(entry)
            else:
                ctx_universal_rules.append(entry)
            if any(d[0] == "display" for d in pre_decls):
                ctx_disp_orders.add(r_order)
            if not has_lang_ctx and _css_rule_has_lang(steps, scope_chain):
                has_lang_ctx = True

    # Precompute @property lookup tables once per stylesheet (O(1) per element).
    prop_initials: dict[str, str] = {pk: pdef[2] for pk, pdef in prop_defs.items() if pdef[2] is not None}
    non_inheriting: frozenset[str] = frozenset(pk for pk, pdef in prop_defs.items() if not pdef[1])

    has_use = False
    used_ids: set[str] = set()
    if record_use_vars:
        scan_st: list[ET.Element] = [root]
        while scan_st:
            sn = scan_st.pop()
            if _strip_ns(sn.tag) == "use":
                has_use = True
                tid = _use_href_id(sn)
                if tid is not None:
                    used_ids.add(tid)
            scan_st.extend(sn)
    has_ctx_rules = bool(used_ids) and bool(ctx_orders)
    orig_snapshots: list[tuple[dict, dict[str, str]]] = []
    light_ctx_matches: list[list[tuple[int, int]]] = []
    dom_xml_nodes: list[ET.Element] = []
    target_nids: dict[str, int] = {}
    use_target_langs: dict[str, set[str | None]] = {}
    use_nid_target: dict[int, str] = {}

    def eval_rolling(cands: dict[str, list[tuple]], env) -> dict[str, str | None]:
        declared = [_CssDeclared(cs, max_layer_rank) for cs in cands.values()]
        return _css_eval_custom_props(
            list(cands), [d.standing()[1] for d in declared], env, prop_defs, prop_initials, non_inheriting, declared
        )

    use_records: list[tuple] = []
    use_envs: list[tuple] = []
    use_env_nodes: list[ET.Element] = []

    # Iterative DFS maintaining computed geometry properties `geom_stack`,
    # `font_stack`, and `custom_stack` so arbitrarily deep SVG trees never
    # overflow Python's recursion limit.
    dom = _build_css_dom(root) if has_active_rules else []
    css_cache: dict = {}
    dom_cursor = [0]
    geom_stack: list[dict[str, str]] = []
    font_stack: list[float] = []
    custom_stack: list = []
    root_font_ref: list[float] = [16.0]
    # Stack entries: (node, entering)
    stack: list[tuple[ET.Element, bool]] = [(root, True)]
    while stack:
        node, entering = stack.pop()
        if not entering:
            geom_stack.pop()
            font_stack.pop()
            custom_stack.pop()
            continue
        node.attrib.pop(_CSS_USE_DATA_ATTR, None)
        node.attrib.pop(_CSS_USE_ENV_ATTR, None)
        node.attrib.pop(_CSS_USE_VARS_ATTR, None)
        node.attrib.pop(_CSS_USE_ORIG_ATTR, None)
        tag = _strip_ns(node.tag)
        nid = dom_cursor[0]
        if dom:
            dom_cursor[0] += 1
        if has_ctx_rules:
            dom_xml_nodes.append(node)
            if node is not root:
                oid = len(orig_snapshots)
                orig_snapshots.append((dom[nid], dict(node.attrib)))
                node.attrib[_CSS_USE_ORIG_ATTR] = str(oid)
                el_id = dom[nid]["id"]
                if el_id is not None and el_id in used_ids and el_id not in target_nids:
                    target_nids[el_id] = nid
        parent_geom = geom_stack[-1] if geom_stack else {}
        parent_font = font_stack[-1] if font_stack else 16.0
        parent_custom = custom_stack[-1] if custom_stack else None
        is_root_node = node is root
        my_geom, my_font, my_custom_env, ctx_m, saved_pending, custom_cands, saved_rl_std = _css_apply_node_style(
            node, tag, tag, is_root_node, dom, nid, css_cache,
            rules_by_tag, universal_rules, has_active_rules,
            parent_geom, parent_font, parent_custom,
            root_font_ref, root_vp_ref,
            prop_defs, prop_initials, non_inheriting, max_layer_rank, eval_rolling,
            ctx_orders=ctx_orders if has_ctx_rules else None,
            record_vars=has_use,
            include_unread_css=include_unread_css,
        )
        if has_ctx_rules:
            light_ctx_matches.append(ctx_m)

        if has_use and (saved_pending or custom_cands or saved_rl_std):
            rid = len(use_records)
            use_records.append((saved_pending, custom_cands, saved_rl_std))
            node.attrib[_CSS_USE_DATA_ATTR] = str(rid)
            if saved_pending or saved_rl_std:
                has_disp = any(p == "display" for p, _ in saved_pending) or any(p == "display" for p, _, _ in saved_rl_std)
                node.attrib[_CSS_USE_VARS_ATTR] = "d" if has_disp else "1"

        kids = list(node)
        if has_use and tag == "use":
            eid = len(use_envs)
            use_lang = dom[nid]["lang"] if dom else None
            use_envs.append((my_custom_env, my_font, my_geom, use_lang))
            node.attrib[_CSS_USE_ENV_ATTR] = str(eid)
            use_env_nodes.append(node)
            if has_ctx_rules and has_lang_ctx:
                tid = _use_href_id(node)
                if tid is not None:
                    use_target_langs.setdefault(tid, set()).add(use_lang)
                    use_nid_target[nid] = tid
        if kids:
            geom_stack.append(my_geom)
            font_stack.append(my_font)
            custom_stack.append(my_custom_env)
            stack.append((node, False))
            for child in reversed(kids):
                stack.append((child, True))

    if has_ctx_rules and target_nids:
        _css_mark_differing_use_targets(
            dom, dom_xml_nodes, target_nids, use_target_langs, use_nid_target,
            ctx_rules_by_tag, ctx_universal_rules, ctx_disp_orders,
            light_ctx_matches, has_lang_ctx,
        )

    if use_records or has_ctx_rules:
        return {
            "prop_defs": prop_defs,
            "prop_initials": prop_initials,
            "non_inheriting": non_inheriting,
            "max_layer_rank": max_layer_rank,
            "eval_rolling": eval_rolling,
            "root_font": root_font_ref[0],
            "root_vp": (root_vp_ref[0], root_vp_ref[1]),
            "records": use_records,
            "use_envs": use_envs,
            "has_ctx_rules": has_ctx_rules,
            "rules_by_tag": rules_by_tag,
            "universal_rules": universal_rules,
            "orig_snapshots": orig_snapshots,
        }
    for un in use_env_nodes:
        un.attrib.pop(_CSS_USE_ENV_ATTR, None)
    return None


def _css_mark_differing_use_targets(
    dom: list[dict],
    dom_xml_nodes: list[ET.Element],
    target_nids: dict[str, int],
    use_target_langs: dict[str, set[str | None]],
    use_nid_target: dict[int, str],
    ctx_rules_by_tag: dict[str, list[tuple]],
    ctx_universal_rules: list[tuple],
    ctx_disp_orders: set[int],
    light_ctx_matches: list[list[tuple[int, int]]],
    has_lang_ctx: bool,
) -> None:
    """Tag only `<use>` targets whose shadow-tree context-dependent rule
    matches differ from their light-DOM matches, keeping unaffected copies
    live. Targets are visited in document order (`t_nid`) so budget-bounded
    decisions are deterministic across runs and ports. Total shadow-check
    node visits are bounded to `max(2 * len(dom), 64)` so overlapping nested
    targets stay strictly O(N)."""
    budget = max(2 * len(dom), 64)
    ctx_has_display = bool(ctx_disp_orders)
    sorted_targets = sorted(target_nids.items(), key=lambda kv: kv[1])

    def _mark_open(tn: ET.Element, has_disp: bool) -> None:
        if has_disp:
            tn.attrib[_CSS_USE_VARS_ATTR] = "d"
        elif _CSS_USE_VARS_ATTR not in tn.attrib:
            tn.attrib[_CSS_USE_VARS_ATTR] = "1"

    lang_marked: set[int] = set()
    if has_lang_ctx:
        xml_lang_key = ("http://www.w3.org/XML/1998/namespace", "lang")
        plain_lang_key = ("", "lang")
        lang_queue: list[int] = []
        for tid, t_nid in sorted_targets:
            p_nid = dom[t_nid]["parent"]
            parent_lang = dom[p_nid]["lang"] if p_nid is not None else None
            if any(ul != parent_lang for ul in use_target_langs.get(tid, ())):
                _mark_open(dom_xml_nodes[t_nid], ctx_has_display)
                lang_marked.add(t_nid)
                lang_queue.append(t_nid)
        lang_visited: set[int] = set()
        while lang_queue:
            desc_st: list[int] = [lang_queue.pop()]
            while desc_st:
                cur_nid = desc_st.pop()
                if cur_nid in lang_visited:
                    continue
                cur_attrs = dom[cur_nid]["attrs"]
                if xml_lang_key in cur_attrs or plain_lang_key in cur_attrs:
                    continue
                lang_visited.add(cur_nid)
                inner_tid = use_nid_target.get(cur_nid)
                if inner_tid is not None:
                    inner_nid = target_nids.get(inner_tid)
                    if inner_nid is not None and inner_nid not in lang_marked:
                        lang_marked.add(inner_nid)
                        _mark_open(dom_xml_nodes[inner_nid], ctx_has_display)
                        lang_queue.append(inner_nid)
                for ch_nid in reversed(dom[cur_nid]["children"]):
                    desc_st.append(ch_nid)

    for tid, t_nid in sorted_targets:
        if t_nid in lang_marked:
            continue
        t_node = dom_xml_nodes[t_nid]
        sub_orig: list[int] = []
        mini_dom: list[dict] = []
        st: list[tuple[int, int | None]] = [(t_nid, None)]
        over_budget = False
        while st:
            orig_nid, mini_parent = st.pop()
            budget -= 1
            if budget < 0:
                over_budget = True
                break
            src = dom[orig_nid]
            s_nid = len(mini_dom)
            sub_orig.append(orig_nid)
            entry = dict(src)
            entry["parent"] = mini_parent
            entry["children"] = []
            entry["is_shadow"] = True
            if mini_parent is None:
                entry["child_index"] = 0
                entry["type_index"] = 0
                entry["type_count"] = 1
            else:
                mini_dom[mini_parent]["children"].append(s_nid)
            mini_dom.append(entry)
            for ch_nid in reversed(src["children"]):
                st.append((ch_nid, s_nid))
        if over_budget:
            _mark_open(t_node, ctx_has_display)
            continue
        mini_cache: dict = {}
        for s_nid, orig_nid in enumerate(sub_orig):
            tag = mini_dom[s_nid]["tag"]
            tb = ctx_rules_by_tag.get(tag)
            buckets = (tb, ctx_universal_rules) if tb else (ctx_universal_rules,)
            shadow_m: list[tuple[int, int]] = []
            for bucket in buckets:
                for steps, _weight, _pre_decls, r_order, scope_chain in bucket:
                    if scope_chain:
                        prox = _css_match_scoped_rule(steps, scope_chain, mini_dom, s_nid, mini_cache)
                        if prox is None:
                            continue
                        shadow_m.append((r_order, prox))
                    elif _css_selects_dom(steps, mini_dom, s_nid, None, mini_cache):
                        shadow_m.append((r_order, -1))
            light_m = light_ctx_matches[orig_nid]
            if shadow_m != light_m:
                diff_disp = (
                    s_nid == 0
                    and bool(ctx_disp_orders)
                    and bool({r for r, _ in set(shadow_m) ^ set(light_m)} & ctx_disp_orders)
                )
                _mark_open(t_node, diff_disp)
                break


def _build_shadow_css_dom(
    shadow_root: ET.Element,
    orig_snapshots: list[tuple[dict, dict[str, str]]],
    init_lang: str | None,
) -> tuple[list[dict], list[ET.Element]]:
    """Build a standalone CSS DOM for one `<use>` shadow tree rooted at
    `shadow_root`, reusing pre-CSS light-DOM entries and stopping at nested
    opened `<use>` elements (Row 790)."""
    dom: list[dict] = []
    xml_nodes: list[ET.Element] = []
    stack: list[tuple[ET.Element, int | None, str | None]] = [(shadow_root, None, init_lang)]
    while stack:
        node, parent_id, inh_lang = stack.pop()
        src_entry = orig_snapshots[int(node.attrib[_CSS_USE_ORIG_ATTR])][0]
        attrs = src_entry["attrs"]
        own_lang = attrs.get(("http://www.w3.org/XML/1998/namespace", "lang"))
        if own_lang is None:
            own_lang = attrs.get(("", "lang"))
        lang = own_lang if own_lang is not None else inh_lang
        is_nested_use = _USE_OPENED_ATTR in node.attrib
        nid = len(dom)
        child_idx = 0
        if parent_id is not None:
            child_idx = len(dom[parent_id]["children"])
            dom[parent_id]["children"].append(nid)
        entry = dict(src_entry)
        entry["parent"] = parent_id
        entry["children"] = []
        entry["child_index"] = child_idx
        entry["type_index"] = 0
        entry["type_count"] = 1
        entry["lang"] = lang
        entry["is_shadow"] = True
        dom.append(entry)
        xml_nodes.append(node)
        if not is_nested_use:
            for ch in reversed(list(node)):
                stack.append((ch, nid, lang))
    for entry in dom:
        kids_ids = entry["children"]
        if kids_ids:
            counts: dict[tuple[str, str], int] = {}
            for cid in kids_ids:
                key = (dom[cid]["ns"], dom[cid]["tag"])
                idx_t = counts.get(key, 0)
                dom[cid]["type_index"] = idx_t
                counts[key] = idx_t + 1
            for cid in kids_ids:
                dom[cid]["type_count"] = counts[(dom[cid]["ns"], dom[cid]["tag"])]
    return dom, xml_nodes


def _reapply_css_shadow_trees(
    init_trees: list[tuple[ET.Element, object, float, dict[str, str], str | None]],
    ctx: dict,
) -> None:
    """Re-match stylesheet rules and re-resolve custom properties inside each
    opened `<use>` shadow tree as its own standalone tree (Row 790)."""
    prop_defs = ctx["prop_defs"]
    prop_initials = ctx["prop_initials"]
    non_inheriting = ctx["non_inheriting"]
    max_layer_rank = ctx["max_layer_rank"]
    eval_rolling = ctx["eval_rolling"]
    root_font_ref = [ctx["root_font"]]
    root_vp_ref = list(ctx["root_vp"])
    rules_by_tag = ctx["rules_by_tag"]
    universal_rules = ctx["universal_rules"]
    orig_snapshots = ctx["orig_snapshots"]

    queue = list(init_trees)
    while queue:
        shadow_root, use_custom, use_font, use_geom, use_lang = queue.pop()
        sdom, snodes = _build_shadow_css_dom(shadow_root, orig_snapshots, use_lang)
        scache: dict = {}
        geom_stack: list[dict[str, str]] = [use_geom]
        font_stack: list[float] = [use_font]
        custom_stack: list = [use_custom]
        # Stack entries: (nid, entering)
        walk: list[tuple[int, bool]] = [(0, True)]
        while walk:
            nid, entering = walk.pop()
            if not entering:
                geom_stack.pop()
                font_stack.pop()
                custom_stack.pop()
                continue
            node = snodes[nid]
            is_opened_use = _USE_OPENED_ATTR in node.attrib
            oid = int(node.attrib.pop(_CSS_USE_ORIG_ATTR))
            node.attrib.pop(_CSS_USE_ENV_ATTR, None)
            node.attrib.pop(_CSS_USE_DATA_ATTR, None)
            node.attrib.pop(_CSS_USE_VARS_ATTR, None)
            src_entry, orig_attrib = orig_snapshots[oid]
            orig_tag = src_entry["tag"]
            keep_keys = [
                _SOFT_VP_CLIP_ATTR, _USE_WIDTH_ATTR, _USE_HEIGHT_ATTR,
                _TEXTPATH_TRANSFORM_ATTR, _TEXTPATH_PATH_LENGTH_ATTR,
            ]
            if orig_tag == "textPath":
                keep_keys.append("path")
            if orig_tag in ("symbol", "svg") and _strip_ns(node.tag) == "svg":
                keep_keys.extend(("width", "height"))
            preserved = {k: node.attrib[k] for k in keep_keys if k in node.attrib}
            node.attrib.clear()
            for k, v in orig_attrib.items():
                if k not in ("id", _USE_WIDTH_ATTR, _USE_HEIGHT_ATTR):
                    node.attrib[k] = v
            if is_opened_use:
                node.attrib[_USE_OPENED_ATTR] = ""
                for p in ("href", f"{{{_XLINK_NS}}}href", "xlink:href", "width", "height"):
                    node.attrib.pop(p, None)
            node.attrib.update(preserved)

            geom_tag = "use" if is_opened_use else _strip_ns(node.tag)
            my_geom, my_font, my_custom_env, _, _, _, _ = _css_apply_node_style(
                node, orig_tag, geom_tag, False, sdom, nid, scache,
                rules_by_tag, universal_rules, True,
                geom_stack[-1], font_stack[-1], custom_stack[-1],
                root_font_ref, root_vp_ref,
                prop_defs, prop_initials, non_inheriting, max_layer_rank, eval_rolling,
            )

            if is_opened_use:
                for ch in reversed(list(node)):
                    queue.append((ch, my_custom_env, my_font, my_geom, sdom[nid]["lang"]))
            else:
                ch_ids = sdom[nid]["children"]
                if ch_ids:
                    geom_stack.append(my_geom)
                    font_stack.append(my_font)
                    custom_stack.append(my_custom_env)
                    walk.append((nid, False))
                    for cid in reversed(ch_ids):
                        walk.append((cid, True))


def _reapply_css_vars_in_opened_uses(root: ET.Element, ctx: dict) -> None:
    """Re-resolve custom properties and `var(...)` inside opened `<use>` shadow
    subtrees using each `<use>` element's own inherited custom property
    environment (Row 777), and re-match context-dependent stylesheet selectors
    inside each `<use>` shadow tree as a standalone tree (Row 790)."""
    prop_defs = ctx["prop_defs"]
    prop_initials = ctx["prop_initials"]
    non_inheriting = ctx["non_inheriting"]
    max_layer_rank = ctx["max_layer_rank"]
    root_font = ctx["root_font"]
    root_vw, root_vh = ctx["root_vp"]
    records = ctx["records"]
    use_envs = ctx["use_envs"]
    has_ctx_rules = ctx.get("has_ctx_rules", False)

    if has_ctx_rules:
        shadow_roots: list[tuple[ET.Element, object, float, dict[str, str], str | None]] = []
        scan: list[ET.Element] = [root]
        while scan:
            node = scan.pop()
            env_id_s = node.attrib.pop(_CSS_USE_ENV_ATTR, None)
            node.attrib.pop(_CSS_USE_DATA_ATTR, None)
            node.attrib.pop(_CSS_USE_VARS_ATTR, None)
            node.attrib.pop(_CSS_USE_ORIG_ATTR, None)
            if _USE_OPENED_ATTR in node.attrib and env_id_s is not None:
                use_custom, use_font, use_geom, use_lang = use_envs[int(env_id_s)]
                for c in reversed(list(node)):
                    shadow_roots.append((c, use_custom, use_font, use_geom, use_lang))
            else:
                for c in reversed(list(node)):
                    scan.append(c)
        if shadow_roots:
            _reapply_css_shadow_trees(shadow_roots, ctx)
        return

    # Stack frames: (node, entering)
    stack: list[tuple[ET.Element, bool]] = [(root, True)]
    geom_stack: list[dict[str, str]] = []
    font_stack: list[float] = []
    custom_stack: list = []
    while stack:
        node, entering = stack.pop()
        if not entering:
            geom_stack.pop()
            font_stack.pop()
            custom_stack.pop()
            continue
        env_id_s = node.attrib.pop(_CSS_USE_ENV_ATTR, None)
        data_id_s = node.attrib.pop(_CSS_USE_DATA_ATTR, None)
        node.attrib.pop(_CSS_USE_VARS_ATTR, None)
        node.attrib.pop(_CSS_USE_ORIG_ATTR, None)
        kids = list(node)

        if not custom_stack:
            # Outside any opened `<use>` subtree: enter one when we hit a
            # top-level opened `<use>` carrying its saved environment.
            if _USE_OPENED_ATTR in node.attrib and env_id_s is not None:
                use_custom, use_font, use_geom, _ = use_envs[int(env_id_s)]
                geom_stack.append(use_geom)
                font_stack.append(use_font)
                custom_stack.append(use_custom)
                stack.append((node, False))
            for c in reversed(kids):
                stack.append((c, True))
            continue

        # Inside an opened `<use>` subtree: re-evaluate this node's own
        # custom properties and `var(...)` declarations against the inherited
        # environment from `<use>`.
        parent_geom = geom_stack[-1]
        parent_font = font_stack[-1]
        parent_custom = custom_stack[-1]
        tag = _strip_ns(node.tag)
        geom_tag = "use" if _USE_OPENED_ATTR in node.attrib else tag

        own_resolved: dict[str, str | None] | None = None
        pending_list: list[tuple[str, str]] = []
        rl_std_list: list[tuple[str, str | None, list[tuple]]] = []
        if data_id_s is not None:
            pending_list, rl_custom_map, rl_std_list = records[int(data_id_s)]
            if rl_custom_map:
                own_resolved = ctx["eval_rolling"](rl_custom_map, parent_custom)

        def my_custom_get(k: str) -> str | None:
            if own_resolved is not None and k in own_resolved:
                return own_resolved[k]
            return _css_env_inherited_or_initial(parent_custom, k, non_inheriting, prop_initials)

        def rolled_in_copy(prop: str, own_attr: str | None, cands: list[tuple]) -> tuple[str, str] | None:
            """What the copy takes: the declaration that wins here, or, with every one rolled
            back, the attribute the element was written with; `None` when it has neither."""
            won = _css_pick_declared(prop, cands, max_layer_rank, my_custom_get, parent_geom)
            if won is not None:
                return won[1:]
            node.attrib.pop(_CSS_TRANSFORM_ATTRS.get(prop, prop), None)
            if own_attr is None:
                return None
            raw = _css_close_open_eof(_strip_css_comments(own_attr))
            if not _css_has_var(raw) or not _css_validate_var_syntax(raw):
                node.attrib[prop] = own_attr
                return None
            return _css_resolve_var_std(prop, raw, my_custom_get, parent_geom)

        # `font-size` first: the lengths of the others go by it. A rolled-back property asks its
        # attribute itself, so the same attribute among the pending ones is not asked again.
        rolled_props = {prop for prop, _, _ in rl_std_list}
        pending_list = [item for item in pending_list if item[0] not in rolled_props]
        fs_pending = next((raw_v for dest, raw_v in pending_list if dest == "font-size"), None)
        for prop, own_attr, cands in rl_std_list:
            if prop == "font-size":
                won = rolled_in_copy(prop, own_attr, cands)
                if won is not None:
                    node.attrib["font-size"] = won[1]
        if fs_pending is not None:
            node.attrib["font-size"] = _css_resolve_var_std("font-size", fs_pending, my_custom_get, parent_geom)[1]

        fs_raw = node.attrib.get("font-size")
        if fs_raw is not None and _ascii_lower(_trim_svg_ws(fs_raw)) not in _SETTLE_TAKES:
            fs_val = _settle_font_size(fs_raw, parent_font, root_font, root_vw, root_vh)
            my_font = fs_val if fs_val is not None else parent_font
        else:
            my_font = parent_font

        _css_absolutize_own_lengths(own_resolved, prop_defs, my_font, root_font, root_vw, root_vh)

        my_geom = _css_node_hands_down_geom(
            node, geom_tag, False, my_font, root_font, root_vw, root_vh
        )

        for prop, own_attr, cands in rl_std_list:
            won = rolled_in_copy(prop, own_attr, cands)
            if won is not None:
                out_prop, val = won
                if out_prop in _CSS_GEOMETRY_PROPERTIES:
                    my_geom[out_prop] = _css_handed_down_geom(out_prop, val, my_font, root_font, root_vw, root_vh)
                _css_write_prop_attr(node, geom_tag, False, out_prop, val)

        for dest, raw_v in pending_list:
            out_prop, val = _css_resolve_var_std(dest, raw_v, my_custom_get, parent_geom)
            if out_prop in _CSS_GEOMETRY_PROPERTIES:
                my_geom[out_prop] = _css_handed_down_geom(out_prop, val, my_font, root_font, root_vw, root_vh)
            _css_write_prop_attr(node, geom_tag, False, out_prop, val)

        if kids:
            my_custom_env = _css_push_custom_env(parent_custom, own_resolved, non_inheriting)
            geom_stack.append(my_geom)
            font_stack.append(my_font)
            custom_stack.append(my_custom_env)
            stack.append((node, False))
            for c in reversed(kids):
                stack.append((c, True))


_SETTLE_PAINT_PROPS = (
    "fill", "fill-opacity", "fill-rule",
    "stroke", "stroke-width", "stroke-opacity", "stroke-linecap",
    "stroke-linejoin", "stroke-miterlimit", "stroke-dasharray", "stroke-dashoffset",
    "paint-order",
)
_SETTLE_FONT_PROPS = (
    "font-family", "font-size", "font-weight", "font-style", "font-variant",
    "text-transform", "text-anchor", "text-decoration", "letter-spacing",
    "line-height", "dominant-baseline", "direction",
)
_SETTLE_SHAPES = frozenset({"rect", "circle", "ellipse", "line", "polyline", "polygon", "path"})
_SETTLE_READABLE = _SETTLE_SHAPES | frozenset({"g", "a", "switch", "svg", "use", "text"})
_DEFS_SERVER_TAGS: frozenset[str] = frozenset({
    "mask", "clipPath", "linearGradient", "radialGradient",
    "pattern", "filter", "marker", "defs", "symbol",
})


def _salvage_defs_servers(root_node: ET.Element) -> list[ET.Element]:
    """Keep paint/mask/clip/defs servers nested inside a dropped `<defs>` master,
    preserving enclosing `<g>`/`<a>` shells (without `id`) for inherited attributes
    while dropping shapes and non-server elements."""
    kept_map: dict[int, list[ET.Element]] = {}
    stack: list[tuple[ET.Element, bool]] = [(root_node, False)]
    while stack:
        nd, visited = stack.pop()
        tag = _strip_ns(nd.tag)
        if tag in _DEFS_SERVER_TAGS:
            kept_map[id(nd)] = [nd]
            continue
        if not visited:
            stack.append((nd, True))
            for c in reversed(list(nd)):
                stack.append((c, False))
            continue
        surviving: list[ET.Element] = []
        for c in nd:
            surviving.extend(kept_map.pop(id(c), ()))
        if not surviving:
            kept_map[id(nd)] = []
        elif tag in ("g", "a"):
            nd.attrib.pop("id", None)
            nd[:] = surviving
            kept_map[id(nd)] = [nd]
        else:
            kept_map[id(nd)] = surviving
    return kept_map.pop(id(root_node), [])
_SETTLE_FOUR = ("fill", "stroke", "font-family", "font-size")
# What a drawing takes from where it stands when it does not say it itself (row 796),
# each a bit above the four.
_SETTLE_FROM_ABOVE = tuple(p for p in (*_SETTLE_PAINT_PROPS, *_SETTLE_FONT_PROPS) if p not in _SETTLE_FOUR)
_SETTLE_SAYS = (*_SETTLE_FOUR, *_SETTLE_FROM_ABOVE)


def _settle_says(*props: str) -> int:
    return sum(1 << _SETTLE_SAYS.index(p) for p in props)


_TAKES_FILL = _settle_says("fill-opacity")
_TAKES_RULE = _settle_says("fill-rule")
_TAKES_STROKE = _settle_says(*(p for p in _SETTLE_FROM_ABOVE if p.startswith("stroke-")))
_TAKES_PAINT_ORDER = _settle_says("paint-order")
_TAKES_LETTERS = _settle_says(*(p for p in _SETTLE_FROM_ABOVE if p in _SETTLE_FONT_PROPS))
_SAYS_NO_FILL, _SAYS_NO_STROKE, _TAKES_SPACES, _TAKES_SIZE, _TAKES_BOX = (1 << (len(_SETTLE_SAYS) + i) for i in range(5))
# What each is where nobody says it.
_SETTLE_UNSAID = {
    "fill-opacity": "1", "fill-rule": "nonzero", "stroke-width": "1", "stroke-opacity": "1",
    "stroke-linecap": "butt", "stroke-linejoin": "miter", "stroke-miterlimit": "4",
    "stroke-dasharray": "none", "stroke-dashoffset": "0", "paint-order": "normal",
    "font-weight": "normal",
    "font-style": "normal", "font-variant": "normal", "text-transform": "none",
    "text-anchor": "start", "text-decoration": "none", "line-height": "normal", "dominant-baseline": "auto",
    "direction": "ltr",
}
_SETTLE_LENGTHS = (
    "x", "y", "width", "height", "rx", "ry", "cx", "cy", "r", "x1", "y1", "x2", "y2",
    "stroke-width", "stroke-dasharray", "stroke-dashoffset", *_CSS_TRANSFORM_PENDING_ATTRS,
)
_SETTLE_TAKES = frozenset({"inherit", "unset", "revert"})
_SETTLE_INHERITED_PROPS = frozenset((*_SETTLE_PAINT_PROPS, *_SETTLE_FONT_PROPS, "color", "visibility", "clip-rule"))
_USE_DEEPEST = 100
_USE_LIVE_LIMIT = 32
_USE_OPENED_ATTR = "data-jas-opened"
_CSS_HIDDEN_ATTR = "data-jas-css-hidden"
_CLIP_SKIP_ATTR = "data-jas-clip-skip"
_SOFT_VP_CLIP_ATTR = "data-jas-soft-vp-clip"
_USE_WIDTH_ATTR = "data-jas-use-w"
_USE_HEIGHT_ATTR = "data-jas-use-h"
_FOREIGN_TEXT_STYLE_ATTR = "data-jas-foreign-text-style"
_SETTLE_FONT_SIZE_KEYWORDS = {
    "xx-small": 9.0,
    "x-small": 10.0,
    "small": 13.0,
    "medium": 16.0,
    "initial": 16.0,
    "large": 18.0,
    "x-large": 24.0,
    "xx-large": 32.0,
    "xxx-large": 48.0,
}


def _settle_is_plain_float(s: str) -> bool:
    return _parse_svg_number_strict(s) is not None


def _settle_font_size(
    raw: str,
    parent: float,
    root_font: float = 16.0,
    root_vw: float = 300.0,
    root_vh: float = 150.0,
) -> float | None:
    s = _trim_svg_ws(raw)
    low = _ascii_lower(s)
    if low in _SETTLE_FONT_SIZE_KEYWORDS:
        return _SETTLE_FONT_SIZE_KEYWORDS[low]
    if low == "smaller":
        return parent / 1.2
    if low == "larger":
        return parent * 1.2
    v = _flatten_svg_length_px(s, parent, parent, root_font, root_vw, root_vh, clamp_non_neg=True)
    return v if (v is not None and v >= 0.0) else None


def _settle_stand(node: ET.Element, here: "_SettleAbove", is_root: bool, sized: bool = True) -> None:
    """Take into `here` what `node` hands down to what stands in it: its named properties,
    its letters, its transform and its drawing. `node` is not changed. Not `sized`: how
    large it is is said elsewhere."""
    node = ET.Element(node.tag, dict(node.attrib))
    _settle_take_named(node, here)
    next_parent_tf = _node_inherited_transform_value(node, here.font, here.parent_tf, is_root=is_root)
    if is_root:
        here.parent_tf = next_parent_tf
        return
    local = _strip_ns(node.tag)
    if not sized:
        here.wide = here.tall = math.nan
    elif local == "svg":
        _, here.wide, here.tall, _ = _flatten_inner_svg_viewport(
            node.attrib, here.wide, here.tall, here.font, here.root_font, here.root_vw, here.root_vh)
    here.parent_tf = next_parent_tf
    if "data-jas-live" in node.attrib:
        here.named.clear()


def _settle_parts(takes: int, here: "_SettleAbove", there: "_SettleAbove") -> bool:
    """Whether what a drawing takes from above, `takes`, is one thing `here` and another `there`."""
    box = (here.wide, here.tall) != (there.wide, there.tall)
    if (
        (there.hidden and not here.hidden)
        or (takes & _TAKES_SPACES and here.keep_spaces != there.keep_spaces)
        or (takes & _TAKES_SIZE and here.font != there.font)
        or (takes & _TAKES_BOX and box)
    ):
        return True
    for i, p in enumerate(_SETTLE_FROM_ABOVE, len(_SETTLE_FOUR)):
        if not takes >> i & 1:
            continue
        if p == "letter-spacing":
            if here.ls != there.ls:
                return True
            continue
        a, b = (h.named.get(p, _SETTLE_UNSAID[p]) for h in (here, there))
        if a != b:
            na, nb = _parse_svg_number_strict(a), _parse_svg_number_strict(b)
            if na is None or na != nb:
                return True
        elif box and "%" in a:
            return True
    return False


def _settle_leaf_takes(node: ET.Element, tag: str, said: int) -> int:
    """What a shape or a text takes from where it stands, `said` being what it and
    the groups round it say."""
    takes = 0
    if tag != "line" and not said & _SAYS_NO_FILL:
        takes |= _TAKES_FILL | (_TAKES_RULE if tag in ("path", "polyline", "polygon") else 0)
    if not said & _SAYS_NO_STROKE:
        takes |= _TAKES_STROKE
    if tag != "line" and not (said & _SAYS_NO_FILL) and not (said & _SAYS_NO_STROKE):
        takes |= _TAKES_PAINT_ORDER
    if tag == "text":
        takes |= _TAKES_LETTERS | _TAKES_SPACES
    return takes & ~said


def _settle_use_sizes(use: ET.Element, target: ET.Element) -> bool:
    """Whether `use` says how large the drawing `target` is; a live copy of one can not say it."""
    return _strip_ns(target.tag) == "svg" and ("width" in use.attrib or "height" in use.attrib)


_SETTLE_LETTER_UNITS = frozenset({"em", "ex", "ch"})


def _settle_goes_by_letters(raw: str) -> bool:
    """Whether a length goes by the size of the letters round it (`rem` goes by the root's)."""
    return any(_ascii_lower(m.group(1)) in _SETTLE_LETTER_UNITS for m in _CSS_NUM_UNIT_RE.finditer(raw))


def _settle_size_goes_by_above(raw: str) -> bool:
    """Whether a `font-size` goes by the size above it, and so says none by itself."""
    return _ascii_lower(raw) in ("smaller", "larger") or "%" in raw or _settle_goes_by_letters(raw)


def _use_href_id(node: ET.Element) -> str | None:
    if "href" in node.attrib:
        href = node.attrib["href"]
    elif f"{{{_XLINK_NS}}}href" in node.attrib:
        href = node.attrib[f"{{{_XLINK_NS}}}href"]
    else:
        href = node.attrib.get("xlink:href")
    if not href:
        return None
    return _link_fragment_id(href)


def _use_inkscape_groupmode(node: ET.Element) -> str | None:
    return node.attrib.get(f"{{{_INKSCAPE_NS}}}groupmode") or node.attrib.get("inkscape:groupmode")


def _move_to_place(
    node: ET.Element,
    vp_w: float,
    vp_h: float,
    font: float = 16.0,
    root_font: float = 16.0,
    root_vw: float = 300.0,
    root_vh: float = 150.0,
) -> None:
    """Fold a `<use>` (or opened `<use>`) `x`/`y` attributes into its innermost transform."""
    x_raw = node.attrib.pop("x", None)
    y_raw = node.attrib.pop("y", None)
    x = _flatten_svg_length_px(x_raw, vp_w, font, root_font, root_vw, root_vh) if x_raw is not None else 0.0
    y = _flatten_svg_length_px(y_raw, vp_h, font, root_font, root_vw, root_vh) if y_raw is not None else 0.0
    x = x if x is not None else 0.0
    y = y if y is not None else 0.0
    if x != 0.0 or y != 0.0:
        outer = _trim_svg_ws(node.attrib.get("transform") or "")
        step = f"translate({x!r},{y!r})"
        node.attrib["transform"] = f"{outer} {step}" if outer else step


def _settle_plain_size(
    node: ET.Element,
    parent: float,
    root_font: float = 16.0,
    root_vw: float = 300.0,
    root_vh: float = 150.0,
) -> float | None:
    raw = node.attrib.pop("font-size", None)
    if raw is None:
        return None
    s = _trim_svg_ws(raw)
    v = _settle_font_size(s, parent, root_font, root_vw, root_vh)
    if v is None:
        return None
    node.attrib["font-size"] = s if _settle_is_plain_float(s) else _fmt_full(v)
    return v


# Where a gradient or a mask stands when it does not say.
_PLACE_DEFAULTS = {
    "linearGradient": {"x1": "0%", "y1": "0%", "x2": "100%", "y2": "0%"},
    "radialGradient": {"cx": "50%", "cy": "50%", "r": "50%"},
    "mask": {"x": "-10%", "y": "-10%", "width": "120%", "height": "120%"},
}


def _settle_place(node: ET.Element, local: str, here: "_SettleAbove") -> None:
    """Where a gradient or a mask stands, all of it, as numbers: parts of the box, or
    lengths on the page it is written in, where a percentage is a part of that page. A unit
    is a unit on the box too (`.5px` is half of it). What cannot be read is as if it were
    not said."""
    units = node.attrib.get("maskUnits" if local == "mask" else "gradientUnits")
    wide, tall = (here.wide, here.tall) if units == "userSpaceOnUse" else (1.0, 1.0)
    wholes = {"x": wide, "y": tall, "r": math.sqrt((wide * wide + tall * tall) / 2.0)}

    def read(p: str, raw: str | None) -> float | None:
        # `x1`, `cx`, `fx` go by the width; `width` and `height` by themselves.
        side = "x" if p == "width" else "y" if p == "height" else p.strip("cf12")
        return _flatten_svg_length_px(raw, wholes[side], here.font, here.root_font, here.root_vw, here.root_vh)

    # The focus is at the middle of the circle unless it is said.
    said = {"fx": "50%", "fy": "50%", "fr": "0%"} if local == "radialGradient" else {}
    for p, default in (_PLACE_DEFAULTS[local] | {k: v for k, v in said.items() if k in node.attrib}).items():
        v = read(p, node.attrib.get(p))
        node.attrib[p] = repr(v if v is not None else read(p, default) or 0.0)


def _settle_start_offset(text_path: ET.Element, here: "_SettleAbove") -> None:
    """How far along its path a text begins: a length as a number, and a sum with a
    percentage in it as a percentage, for here both its path and its units are known. With a
    `pathLength` a length is a part of that. Where no length can be told (a `pathLength` of
    0, or none that can be read) the sum is a percentage only if it has no length in it."""
    raw = text_path.attrib.get("startOffset")
    t = _trim_svg_ws(raw or "")

    def read(whole: float) -> float | None:
        return _flatten_svg_length_px(t, whole, here.font, here.root_font, here.root_vw, here.root_vh)

    if "%" not in t:
        v = read(0.0)
        if v is not None:
            text_path.attrib["startOffset"] = _fmt_full(v)
        return
    if not _is_css_calc(t):
        return
    said = text_path.attrib.get(_TEXTPATH_PATH_LENGTH_ATTR)
    whole = _parse_svg_number_strict(_trim_svg_ws(said)) or 0.0 if said is not None else -1.0
    if whole < 0.0:
        whole = path_length(_text_path_commands(text_path)) / _USER_UNIT_SCALE
    if not (whole > 0.0 and math.isfinite(whole)):
        v = read(0.0)
        if v:
            text_path.attrib["startOffset"] = _fmt_full(v)
            return
        whole = 1.0
    v = read(whole)
    if v is not None:
        share = v / whole * 100.0
        text_path.attrib["startOffset"] = f"{_fmt_full(share)}%" if math.isfinite(share) else _fmt_full(v)


def _settle_gradient_hrefs(root: ET.Element) -> None:
    """Give each gradient what its `href` hands down while an `em` is still an `em`: it goes
    by the letters of the gradient that paints, not of the one that said it."""
    found: dict[str, dict] = {}
    _collect_std_gradients(root, None, found)
    _resolve_std_gradient_hrefs(found)
    for node in root.iter():
        if _strip_ns(node.tag) in ("linearGradient", "radialGradient") and node.get("id") in found:
            attrs = found[node.get("id")]["attrs"]
            for k in _STD_GRADIENT_INHERITED:
                if k in attrs:
                    node.attrib.setdefault(k, attrs[k])


def _settle_remake(node: ET.Element, prop: str, read_fn, non_negative: bool = False) -> None:
    raw = node.attrib.get(prop)
    if raw is None:
        return
    s = _trim_svg_ws(raw)
    if _ascii_lower(s) in _CSS_WIDE_KEYWORDS:
        return
    plain = _parse_svg_number_strict(s)
    if plain is not None:
        if non_negative and plain < 0.0:
            node.attrib.pop(prop, None)
        return
    v = read_fn(s)
    if v is not None and (not non_negative or v >= 0.0):
        node.attrib[prop] = _fmt_full(v)
    else:
        node.attrib.pop(prop, None)


def _resolve_stroke_pct(
    prop: str,
    val: str,
    diagonal: float,
    font: float = 16.0,
    root_font: float = 16.0,
    root_vw: float = 300.0,
    root_vh: float = 150.0,
) -> str:
    """Resolve viewport-% tokens on stroke-width / stroke-dashoffset /
    stroke-dasharray against the painted element's own viewport `diagonal`
    (Row 724). Non-% values pass through unchanged."""
    if "%" not in val or prop not in ("stroke-width", "stroke-dashoffset", "stroke-dasharray"):
        return val
    non_neg = prop != "stroke-dashoffset"
    if prop == "stroke-dasharray":
        toks = _split_comma_wsp(val)
        if not toks:
            return val
        out: list[str] = []
        for t in toks:
            if "%" in t:
                v = _flatten_svg_length_px(t, diagonal, font, root_font, root_vw, root_vh, clamp_non_neg=True)
                if v is None:
                    return val
                out.append(_fmt_full(v))
            else:
                out.append(t)
        return " ".join(out)
    v = _flatten_svg_length_px(val, diagonal, font, root_font, root_vw, root_vh, clamp_non_neg=non_neg)
    return _fmt_full(v) if v is not None else val


def _settle_write_named(
    node: ET.Element,
    named: dict[str, str],
    props: tuple[str, ...],
    diagonal: float = math.nan,
    font: float = 16.0,
    root_font: float = 16.0,
    root_vw: float = 300.0,
    root_vh: float = 150.0,
) -> None:
    current = named.get("color", "rgb(0,0,0)")
    for p in props:
        v = named.get(p)
        if v is None:
            node.attrib.pop(p, None)
        elif _paint_uses_current_color(v):
            node.attrib[p] = _resolve_paint_current_color(v, current)
        else:
            node.attrib[p] = (
                _resolve_stroke_pct(p, v, diagonal, font, root_font, root_vw, root_vh)
                if math.isfinite(diagonal)
                else v
            )


def _max_transform_scale(tf: Transform | None) -> float:
    if tf is None:
        return 1.0
    return max(math.hypot(tf.a, tf.b), math.hypot(tf.c, tf.d))


def _max_stroke_pad(elem: Element) -> float:
    stroke = getattr(elem, "stroke", None)
    own_pad = 0.0
    if stroke is not None:
        half = stroke.width * 0.5
        if stroke.linejoin == LineJoin.MITER:
            own_pad = half * max(stroke.miter_limit, 1.0)
        else:
            own_pad = half
    child_pad = 0.0
    if isinstance(elem, (Group, Layer)):
        for c in elem.children:
            cp = _max_stroke_pad(c)
            if cp > child_pad:
                child_pad = cp
    elif isinstance(elem, TransformedElem):
        child_pad = _max_stroke_pad(elem.child) * _max_transform_scale(elem.matrix)
    return max(own_pad, child_pad) * _max_transform_scale(getattr(elem, "transform", None))


def _element_fits_in_rect(elem: Element, rx: float, ry: float, rw: float, rh: float) -> bool:
    def _child_fits(c: Element) -> bool:
        x, y, w, h = _transformed_element_bounds(c)
        pad = _max_stroke_pad(c)
        return (
            math.isfinite(x)
            and math.isfinite(y)
            and math.isfinite(w)
            and math.isfinite(h)
            and x - pad >= rx
            and y - pad >= ry
            and x + w + pad <= rx + rw
            and y + h + pad <= ry + rh
        )

    if isinstance(elem, (Group, Layer)):
        return all(_child_fits(c) for c in elem.children)
    return _child_fits(elem)


def _soft_symbol_crosses_viewport(node: ET.Element, wide: float, tall: float) -> bool:
    elem = _parse_element(node, {})
    if elem is None:
        return False
    return not _element_fits_in_rect(elem, 0.0, 0.0, _pt(wide), _pt(tall))


def _inherits_transform_prop(node: ET.Element) -> bool:
    return any(
        _ascii_lower(_trim_svg_ws(node.attrib.get(k) or "")) == "inherit"
        for k in _CSS_TRANSFORM_PENDING_ATTRS
    )


def _a_child_inherits_transform(node: ET.Element) -> bool:
    """Whether a child of `node` declares `inherit` on any CSS transform property."""
    return any(_inherits_transform_prop(c) for c in node)


def _takes_from_above(prop: str, raw: str) -> bool:
    """Whether an inherited attribute says nothing of its own: a word that hands down,
    the colour above by its name, or a value outside the grammar."""
    s = _trim_svg_ws(raw)
    low = _ascii_lower(s)
    if low == "initial":
        return False
    if low in _SETTLE_TAKES or (prop == "color" and low == "currentcolor"):
        return True
    return _normalize_css_presentation_value(prop, s, allow_css_wide=False, is_css=False) is None


_SETTLE_NON_INHERITED_FOLD_DROP: tuple[str, ...] = (
    "alignment-baseline",
    "baseline-shift",
    "overflow",
    "unicode-bidi",
    "vector-effect",
    "clip",
    "stop-color",
    "stop-opacity",
    "flood-color",
    "flood-opacity",
    "lighting-color",
)

# Inherited and wrapper attributes that an opened `<use>` wrapper may pass onto
# its sole child on fold (item 195 / orders 378, 390). Reuses
# `_SETTLE_INHERITED_PROPS` (paint, font, color, visibility, clip-rule) plus
# XML/HTML language & space, wrapper identity/compositing attributes, every
# `jas:`/`inkscape:` attribute our writers emit on `<g>`/`<use>`, and
# `_USE_OPENED_ATTR`; `mask-mode` moves only alongside `mask`/`jas:mask`.
# Everything else (shape geometry, text placement/length, `viewBox`, `overflow`,
# `preserveAspectRatio`, `white-space`, etc.) stays behind.
_SETTLE_USE_FOLD_KEEP: frozenset[str] = _SETTLE_INHERITED_PROPS | frozenset((
    "xml:space", "{http://www.w3.org/XML/1998/namespace}space",
    "xml:lang", "{http://www.w3.org/XML/1998/namespace}lang",
    "lang",
    "id", "opacity", "mix-blend-mode", "isolation", "display", "clip-path", "mask",
    "inkscape:label", f"{{{_INKSCAPE_NS}}}label",
    "inkscape:groupmode", f"{{{_INKSCAPE_NS}}}groupmode",
    "jas:locked", f"{{{_JAS_NS}}}locked",
    "jas:mask", f"{{{_JAS_NS}}}mask",
    "jas:visibility", f"{{{_JAS_NS}}}visibility",
    "jas:isolated-blending", f"{{{_JAS_NS}}}isolated-blending",
    "jas:knockout-group", f"{{{_JAS_NS}}}knockout-group",
    "jas:layer-color", f"{{{_JAS_NS}}}layer-color",
    _USE_OPENED_ATTR,
))


def _fold_into_only_child(node: ET.Element, font: float, root_font: float, root_vw: float, root_vh: float) -> bool:
    """Fold an opened `<use>` `<g>` wrapper into its sole readable child when lossless
    (mirroring Rust `foreign::fold_into_only_child`). Mutates `node` in place."""
    if _strip_ns(node.tag) != "g" or len(node) != 1:
        return False
    only = node[0]
    only_tag = _strip_ns(only.tag)
    has_a_place = (
        "transform" in only.attrib
        or only_tag == "svg"
        or (
            (only_tag == "use" or _USE_OPENED_ATTR in only.attrib)
            and ("x" in only.attrib or "y" in only.attrib)
        )
    )
    def _has_mask(el: ET.Element) -> bool:
        a = el.attrib
        return "mask" in a or "jas:mask" in a or f"{{{_JAS_NS}}}mask" in a

    def _has_iso(el: ET.Element) -> bool:
        a = el.attrib
        return "isolation" in a or "jas:isolated-blending" in a or f"{{{_JAS_NS}}}isolated-blending" in a

    def _has_ko(el: ET.Element) -> bool:
        a = el.attrib
        return "jas:knockout-group" in a or f"{{{_JAS_NS}}}knockout-group" in a

    def _has_groupmode(el: ET.Element) -> bool:
        a = el.attrib
        return "inkscape:groupmode" in a or f"{{{_INKSCAPE_NS}}}groupmode" in a

    def _has_layer_color(el: ET.Element) -> bool:
        a = el.attrib
        return "jas:layer-color" in a or f"{{{_JAS_NS}}}layer-color" in a

    node_has_mask = _has_mask(node)
    node_has_iso = _has_iso(node)
    node_has_ko = _has_ko(node)
    node_has_gm = _has_groupmode(node)
    node_has_lc = _has_layer_color(node)
    if (
        only_tag not in _SETTLE_READABLE
        or "data-jas-live" in only.attrib
        or any(k in node.attrib or k in only.attrib for k in _CSS_TRANSFORM_PENDING_ATTRS)
        or ("transform" in node.attrib and _a_child_inherits_transform(only))
        or (("opacity" in node.attrib or node_has_iso or "clip-path" in node.attrib or node_has_mask) and "mix-blend-mode" in only.attrib)
        or ((node_has_iso or node_has_ko or node_has_gm or node_has_lc) and only_tag not in ("g", "svg", "a", "switch"))
        or any(p in node.attrib and p in only.attrib for p in ("opacity", "mix-blend-mode", "display", "clip-path"))
        or (node_has_mask and _has_mask(only))
        or (node_has_iso and _has_iso(only))
        or (node_has_ko and _has_ko(only))
        or (node_has_gm and _has_groupmode(only))
        or (node_has_lc and _has_layer_color(only))
        or (
            "color" in node.attrib
            and "color" in only.attrib
            and not (_trim_svg_ws(only.attrib["color"]).isascii() and _ascii_lower(_trim_svg_ws(only.attrib["color"])) == "currentcolor")
            and _color_uses_current_color(only.attrib["color"])
        )
        or (has_a_place and ("clip-path" in node.attrib or node_has_mask))
    ):
        return False
    for p in list(only.attrib.keys()):
        if p in _SETTLE_INHERITED_PROPS and _takes_from_above(p, only.attrib[p]):
            del only.attrib[p]
    for p in _SETTLE_NON_INHERITED_FOLD_DROP:
        if p in node.attrib:
            parent_v = node.attrib.pop(p)
            if p in only.attrib and _ascii_lower(_trim_svg_ws(only.attrib[p])) == "inherit":
                only.attrib[p] = parent_v
    if "text-decoration" in node.attrib and "text-decoration" in only.attrib:
        only.attrib["text-decoration"] = _add_lines(_lines_said(node), _lines_said(only))
    _settle_plain_size(only, font, root_font, root_vw, root_vh)
    outer_tf = node.attrib.pop("transform", None)
    inner_tf = only.attrib.pop("transform", None)
    if outer_tf is not None and inner_tf is not None:
        only.attrib["transform"] = f"{outer_tf} {inner_tf}"
    elif outer_tf is not None:
        only.attrib["transform"] = outer_tf
    elif inner_tf is not None:
        only.attrib["transform"] = inner_tf
    if node_has_mask:
        only.attrib.pop("mask-mode", None)
        mm = node.attrib.get("mask-mode")
        if mm is not None:
            only.attrib["mask-mode"] = mm
    for k, v in node.attrib.items():
        if k in _SETTLE_USE_FOLD_KEEP and k not in only.attrib:
            only.attrib[k] = v
    node.tag = only.tag
    node.attrib.clear()
    node.attrib.update(only.attrib)
    node.text = only.text
    node[:] = list(only)
    return True


def _clone_et_tree(root: ET.Element) -> ET.Element:
    """Iterative deep copy of an ElementTree subtree (never hits recursion limit)."""
    root_copy = ET.Element(root.tag, dict(root.attrib))
    root_copy.text = root.text
    root_copy.tail = root.tail
    stack: list[tuple[ET.Element, ET.Element]] = [(root, root_copy)]
    while stack:
        src, dst = stack.pop()
        for ch in src:
            ch_copy = ET.Element(ch.tag, dict(ch.attrib))
            ch_copy.text = ch.text
            ch_copy.tail = ch.tail
            dst.append(ch_copy)
            stack.append((ch, ch_copy))
    return root_copy


def _hoist_legacy_transformed_ids(root: ET.Element) -> None:
    """Hoist `id` from a legacy `<g data-jas-live="transformed">` child onto the
    wrapper before `_open_uses`, post-order so nested legacy wrappers hoist all
    the way out and both canvas targets and `<defs>` symbol masters stay live.
    Mirrors Rust `hoist_legacy_transformed_ids` and Swift `hoistLegacyTransformedIds`."""
    post: list[ET.Element] = []
    stack: list[ET.Element] = [root]
    while stack:
        nd = stack.pop()
        post.append(nd)
        stack.extend(nd)
    for nd in reversed(post):
        if _strip_ns(nd.tag) != "g" or nd.attrib.get("data-jas-live") != "transformed":
            continue
        if nd.attrib.get("id") is not None:
            continue
        src = None
        for ch in nd:
            if _strip_ns(ch.tag) == "g" and ch.attrib.get("data-jas-transformed-source") == "true":
                src = ch
                break
        container = src if src is not None else nd
        kids = [c for c in container if _strip_ns(c.tag) not in ("title", "desc", "metadata")]
        if len(kids) == 1:
            cid = kids[0].attrib.get("id")
            if cid is not None:
                nd.attrib["id"] = cid
                del kids[0].attrib["id"]


def _open_uses(root: ET.Element) -> bool:
    """Open `<use>` elements whose target cannot stay a live reference
    (mirroring Rust `foreign::open_uses`, Row 639). Returns True if any `<use>`
    was expanded."""
    has_use = False
    has_tp = False
    scan = [c for c in root if c.tag != _UNDRAWN_TAG]
    while scan:
        n = scan.pop()
        ntag = _strip_ns(n.tag)
        if ntag == "use":
            has_use = True
        elif ntag == "textPath":
            has_tp = True
        if has_use and has_tp:
            break
        scan.extend(n)
    if not (has_use or has_tp):
        return False

    ns_prefix = f"{{{_SVG_NS}}}" if root.tag.startswith(f"{{{_SVG_NS}}}") else ""
    g_tag = f"{ns_prefix}g"
    svg_tag = f"{ns_prefix}svg"

    source = _clone_et_tree(root)
    named: dict[str, list] = {}  # id -> [source_node, held_bool]
    masters: list[ET.Element] = []
    parent_of: dict[int, ET.Element] = {}
    root_w = 300.0
    root_h = 150.0
    root_font = 16.0
    root_vw = 300.0
    root_vh = 150.0
    _rf = _settle_plain_size(source, 16.0, 16.0, *_root_viewport_size(source.attrib, 16.0))
    root_font = _rf if _rf is not None else 16.0
    root_vw, root_vh = _root_viewport_size(source.attrib, root_font)
    _vb = _flatten_view_box(source.attrib)
    if _vb is not None:
        root_w, root_h = _vb[2], _vb[3]
    else:
        _rw = _flatten_svg_length_px(source.attrib.get("width"), 300.0, root_font, root_font, root_vw, root_vh)
        _rh = _flatten_svg_length_px(source.attrib.get("height"), 150.0, root_font, root_font, root_vw, root_vh)
        root_w = _rw if _rw is not None else 300.0
        root_h = _rh if _rh is not None else 150.0

    def name_all(start_node: ET.Element, root_held: bool) -> None:
        st: list[tuple[ET.Element, bool]] = [(start_node, root_held)]
        while st:
            nd, held = st.pop()
            held = held and (_strip_ns(nd.tag) in _SETTLE_READABLE)
            nid = nd.attrib.get("id")
            if nid is not None and nid not in named:
                named[nid] = [nd, held]
            kids = list(nd)
            if _strip_ns(nd.tag) == "switch":
                chosen = _flatten_first_drawn(kids)
                for c in reversed(kids):
                    parent_of[id(c)] = nd
                    st.append((c, held and (c is chosen)))
            else:
                for c in reversed(kids):
                    parent_of[id(c)] = nd
                    st.append((c, held))

    for child in source:
        parent_of[id(child)] = source
        if _strip_ns(child.tag) == "defs":
            for m in child:
                parent_of[id(m)] = child
                name_all(m, True)
                if _strip_ns(m.tag) in _SETTLE_READABLE:
                    masters.append(m)
        else:
            name_all(child, True)
            ctag = _strip_ns(child.tag)
            becomes_layer = (
                ctag not in _SETTLE_SHAPES
                and ctag not in ("use", "text")
                and _use_inkscape_groupmode(child) != "layer"
            )
            cid = child.attrib.get("id")
            if cid is not None and becomes_layer and cid in named and named[cid][0] is child:
                named[cid][1] = False

    painted_cache: dict[int, tuple[int, int, int] | None] = {}
    # What each container of the source hands down, asked once.
    stands: dict[int, _SettleAbove] = {}

    def stands_in(node: ET.Element | None) -> _SettleAbove:
        """What `node` of the source hands down to what stands in it."""
        chain: list[ET.Element] = []
        while node is not None and id(node) not in stands:
            chain.append(node)
            node = parent_of.get(id(node))
        here = stands[id(node)] if node is not None else _SettleAbove(
            {}, root_w, root_h, root_font, False, False, _USER_UNIT_SCALE, root_font, None, root_vw, root_vh)
        for nd in reversed(chain):
            here = here.clone()
            _settle_stand(nd, here, nd is source)
            stands[id(nd)] = here
        return here
    inside: list[str] = []
    room = [_FLATTEN_USE_CLONE_LIMIT]
    opened_any = [False]

    def lookup_target(nd: ET.Element) -> tuple[ET.Element, bool] | None:
        tid = _use_href_id(nd)
        if tid is None:
            return None
        entry = named.get(tid)
        return (entry[0], entry[1]) if entry is not None else None

    def let_go(start_node: ET.Element) -> None:
        st = [start_node]
        while st:
            nd = st.pop()
            nid = nd.attrib.get("id")
            if nid is not None and nid in named and named[nid][0] is nd:
                named[nid][1] = False
            st.extend(nd)

    def target_painted(nd: ET.Element, depth: int) -> tuple[int, int, int] | None:
        key = id(nd)
        if key in painted_cache:
            return painted_cache[key]
        painted_cache[key] = None
        res = all_painted(nd, 0, depth)
        painted_cache[key] = res
        return res

    def all_painted(start_node: ET.Element, init_above: int, depth: int) -> tuple[int, int, int] | None:
        """Of a drawing that says all its own paint: how deep its uses go, how deep its
        groups, and what it takes from where it stands all the same. None of another."""
        if _inherits_transform_prop(start_node):
            return None
        st: list[tuple[ET.Element, int, int]] = [(start_node, init_above, 0)]
        max_hops = 0
        max_groups = 0
        takes = 0
        while st:
            nd, above, rel_groups = st.pop()
            if _CSS_USE_VARS_ATTR in nd.attrib:
                return None
            vis = nd.attrib.get("visibility")
            if vis is not None and _trim_svg_ws(vis) not in _SETTLE_TAKES:
                return None
            said = above
            for bit_idx, prop in enumerate(_SETTLE_FOUR):
                val = nd.attrib.get(prop)
                if val is not None:
                    v_s = _trim_svg_ws(val)
                    if (
                        v_s not in _SETTLE_TAKES
                        and not _paint_uses_current_color(v_s)
                        and (prop not in ("fill", "stroke") or _is_valid_paint_value(val))
                        and (prop != "font-size" or not _settle_size_goes_by_above(v_s))
                    ):
                        said |= 1 << bit_idx
                        if bit_idx < 2:
                            no = (_SAYS_NO_FILL, _SAYS_NO_STROKE)[bit_idx]
                            said = said | no if _ascii_lower(v_s) == "none" else said & ~no
            for bit_idx, prop in enumerate(_SETTLE_FROM_ABOVE, len(_SETTLE_FOUR)):
                val = nd.attrib.get(prop)
                # A text that says a line has those of what stands round it too.
                if val is not None and prop != "text-decoration" and not _takes_from_above(prop, val):
                    said |= 1 << bit_idx
            tag = _strip_ns(nd.tag)
            lengths = [nd.attrib[p] for p in _SETTLE_LENGTHS if p in nd.attrib]
            origin_takes_box = any(
                _ascii_lower(_trim_svg_ws(nd.attrib[p])) in ("initial", "unset")
                for p in (_CSS_TRANSFORM_ORIGIN_ATTR, "transform-origin")
                if p in nd.attrib
            )
            if origin_takes_box or any("%" in v for v in lengths) or (tag == "svg" and not ("width" in nd.attrib and "height" in nd.attrib)):
                takes |= _TAKES_BOX
            if not said & 0b1000 and any(_settle_goes_by_letters(v) for v in lengths):
                takes |= _TAKES_SIZE
            g = rel_groups + (1 if tag in ("g", "a", "switch", "svg") else 0)
            if g > _MAX_GROUP_DEPTH:
                return None
            if tag == "line":
                if (said & 0b10) == 0:
                    return None
                takes |= _settle_leaf_takes(nd, tag, said)
                if g > max_groups:
                    max_groups = g
            elif tag == "text":
                if (said & 0b1111) != 0b1111:
                    return None
                takes |= _settle_leaf_takes(nd, tag, said)
                if g > max_groups:
                    max_groups = g
            elif tag in _SETTLE_SHAPES:
                if (said & 0b11) != 0b11:
                    return None
                takes |= _settle_leaf_takes(nd, tag, said)
                if g > max_groups:
                    max_groups = g
            elif tag == "use":
                tgt = lookup_target(nd)
                if tgt is None or _UNDRAWN_ATTR in tgt[0].attrib:
                    if g > max_groups:
                        max_groups = g
                else:
                    t_node, t_held = tgt
                    if t_held and depth < _USE_LIVE_LIMIT:
                        sub = target_painted(t_node, depth + 1)
                        if (
                            sub is None or _settle_use_sizes(nd, t_node)
                            or _settle_parts(sub[2], stands_in(nd), stands_in(parent_of.get(id(t_node))))
                        ):
                            return None
                        takes |= sub[2] & ~(said | (_TAKES_SIZE if said & 0b1000 else 0))
                        total_hops = sub[0] + 1
                        total_g = g + sub[1]
                        if total_hops > _USE_LIVE_LIMIT or total_g > _MAX_GROUP_DEPTH:
                            return None
                        if total_hops > max_hops:
                            max_hops = total_hops
                        if total_g > max_groups:
                            max_groups = total_g
                    else:
                        return None
            else:
                if g > max_groups:
                    max_groups = g
                for c in reversed(list(nd)):
                    st.append((c, said, g))
        return (max_hops, max_groups, takes)

    # Prune <defs> masters that do not paint themselves (fixed-point loop).
    round_num = 0
    while True:
        kept: list[ET.Element] = []
        gone: list[ET.Element] = []
        for m in masters:
            if round_num < _USE_LIVE_LIMIT and bool(m.attrib.get("id")) and target_painted(m, 0) is not None:
                kept.append(m)
            else:
                gone.append(m)
        masters = kept
        if not gone:
            break
        for m in gone:
            let_go(m)
        painted_cache.clear()
        round_num += 1

    kept_master_ids = {id(m) for m in masters}
    for r_child, s_child in zip(list(root), list(source)):
        if _strip_ns(r_child.tag) == "defs":
            new_defs: list[ET.Element] = []
            for rm, sm in zip(list(r_child), list(s_child)):
                if _strip_ns(rm.tag) not in _SETTLE_READABLE or id(sm) in kept_master_ids:
                    new_defs.append(rm)
                else:
                    new_defs.extend(_salvage_defs_servers(rm))
            r_child[:] = new_defs

    def clone_without_ids(src_node: ET.Element) -> ET.Element | None:
        if room[0] <= 0:
            return None
        room[0] -= 1
        root_attrs = {k: v for k, v in src_node.attrib.items() if k not in ("id", _CSS_USE_ENV_ATTR)}
        root_copy = ET.Element(src_node.tag, root_attrs)
        root_copy.text = src_node.text
        st: list[tuple[ET.Element, ET.Element]] = [(src_node, root_copy)]
        while st:
            orig, dst = st.pop()
            for c in orig:
                if room[0] <= 0:
                    return None
                room[0] -= 1
                c_attrs = {k: v for k, v in c.attrib.items() if k not in ("id", _CSS_USE_ENV_ATTR)}
                c_copy = ET.Element(c.tag, c_attrs)
                c_copy.text = c.text
                c_copy.tail = c.tail
                dst.append(c_copy)
                st.append((c, c_copy))
        return root_copy

    def finalize_use(use_node: ET.Element, copy_node: ET.Element) -> ET.Element | None:
        ctag = _strip_ns(copy_node.tag)
        has_content = len(copy_node) > 0 or (ctag == "text" and bool(copy_node.text))
        if not has_content and ctag not in _SETTLE_SHAPES and ctag != "use":
            return None
        for p in ("href", f"{{{_XLINK_NS}}}href", "xlink:href"):
            use_node.attrib.pop(p, None)
        if ctag in ("symbol", "svg"):
            for p, stash in (("width", _USE_WIDTH_ATTR), ("height", _USE_HEIGHT_ATTR)):
                copy_node.attrib.pop(stash, None)
                v = use_node.attrib.pop(p, None)
                if v is not None:
                    copy_node.attrib[stash] = v
        else:
            for p in ("width", "height"):
                use_node.attrib.pop(p, None)
        use_node.tag = g_tag
        use_node.text = ""
        use_node[:] = [copy_node]
        use_node.attrib[_USE_OPENED_ATTR] = ""
        return use_node

    def settle_path_transform(target_node: ET.Element) -> str | None:
        if _ascii_lower(_trim_svg_ws(target_node.attrib.get("display") or "")) == "none":
            return None
        if "transform" not in target_node.attrib and not any(
            k in target_node.attrib for k in _CSS_TRANSFORM_PENDING_ATTRS
        ):
            return None
        ancestors: list[ET.Element] = []
        cur = parent_of.get(id(target_node))
        while cur is not None:
            ancestors.append(cur)
            cur = parent_of.get(id(cur))
        child = target_node
        for node in (target_node, *ancestors):
            tag = _strip_ns(node.tag)
            if tag not in _TEXTPATH_PATH_STANDS_IN:
                return None
            if tag == "switch" and _flatten_first_drawn(list(node)) is not child:
                return None
            child = node
        here = stands_in(parent_of.get(id(target_node))).clone()
        p_clone = ET.Element(target_node.tag, dict(target_node.attrib))
        _settle_take_named(p_clone, here)
        diagonal = math.sqrt((here.wide * here.wide + here.tall * here.tall) / 2.0)
        _settle_write_named(
            p_clone, here.named, _SETTLE_PAINT_PROPS, diagonal,
            here.font, here.root_font, here.root_vw, here.root_vh,
        )
        _settle_transform(
            p_clone, here.wide, here.tall, here.font, here.unit,
            here.root_font, here.parent_tf, here.root_vw, here.root_vh,
        )
        return p_clone.attrib.get("transform")

    def bring_path(tp_node: ET.Element) -> None:
        tp_node.attrib.pop(_TEXTPATH_TRANSFORM_ATTR, None)
        tp_node.attrib.pop(_TEXTPATH_PATH_LENGTH_ATTR, None)
        tp_node.attrib.pop(_TEXTPATH_EXTRA_OFFSET_ATTR, None)
        if "path" in tp_node.attrib:
            raw_p = tp_node.attrib["path"]
            if _trim_svg_ws(raw_p) == "" or _parse_path_d(raw_p):
                return
        elif "d" in tp_node.attrib:
            return
        tgt = lookup_target(tp_node)
        if tgt is not None and "d" in tgt[0].attrib:
            tp_node.attrib["path"] = tgt[0].attrib["d"]
            tf_str = settle_path_transform(tgt[0])
            if tf_str is not None:
                tp_node.attrib[_TEXTPATH_TRANSFORM_ATTR] = tf_str
            raw_pl = tgt[0].attrib.get("pathLength")
            if raw_pl is not None:
                tp_node.attrib[_TEXTPATH_PATH_LENGTH_ATTR] = raw_pl

    # Iterative tree walk matching Rust Opening::walk.
    # Frame forms: ["children", elem_or_None, iter_kids, done_list, groups, in_clip, above]
    #              ["finalize", use_node, above]
    # `above` is what the frame's element hands down, None until it is asked.
    wstack: list = [["children", None, iter(list(root)), [], 0, False, stands_in(source)]]

    def stays_live(use_node: ET.Element, t_node: ET.Element, takes: int) -> bool:
        """Whether the target looks where the use stands as it does in its own place."""
        at = len(wstack)
        while wstack[at - 1][-1] is None:
            at -= 1
        here = wstack[at - 1][-1]
        for i in range(at, len(wstack)):
            here = here.clone()
            nd = wstack[i][1]
            tag = _strip_ns(nd.tag)
            _settle_stand(nd, here, False, not (tag == "symbol" or (tag == "svg" and wstack[i - 1][0] == "finalize")))
            wstack[i][-1] = here
        here = here.clone()
        _settle_stand(use_node, here, False)
        return not _settle_parts(takes, here, stands_in(parent_of.get(id(t_node))))

    def finish_node(finished: ET.Element | None) -> None:
        cur = finished
        while wstack:
            top = wstack[-1]
            if top[0] == "children":
                if cur is not None:
                    top[3].append(cur)
                break
            else:
                wstack.pop()
                inside.pop()
                use_node = top[1]
                cur = finalize_use(use_node, cur) if cur is not None else None

    while wstack:
        top = wstack[-1]
        assert top[0] == "children"
        parent_groups = top[4]
        parent_in_clip = top[5]
        try:
            child = next(top[2])
        except StopIteration:
            wstack.pop()
            elem, done = top[1], top[3]
            if elem is not None:
                elem[:] = done
                finish_node(elem)
            else:
                root[:] = done
            continue

        cur_groups = parent_groups
        while True:
            tag = _strip_ns(child.tag)
            if tag == "use":
                tgt = lookup_target(child)
                if tgt is None:
                    finish_node(child)
                    break
                t_node, t_held = tgt
                if _UNDRAWN_ATTR in t_node.attrib:
                    finish_node(None)
                    break
                t_tag = _strip_ns(t_node.tag)
                if parent_in_clip and t_tag not in _SETTLE_SHAPES and t_tag != "text":
                    finish_node(None)
                    break
                if _trim_svg_ws(t_node.attrib.get("display", "")) == "none" and t_node.attrib.get(_CSS_USE_VARS_ATTR) != "d":
                    child.attrib["display"] = "none"
                tp_res = target_painted(t_node, 0) if t_held else None
                # A clip is made of its shapes' outlines alone, so a use in one is always
                # opened: a live copy would bring the target's paint (row 868).
                if (
                    not parent_in_clip and t_held and tp_res is not None and cur_groups + tp_res[1] <= _MAX_GROUP_DEPTH
                    and not _settle_use_sizes(child, t_node) and stays_live(child, t_node, tp_res[2])
                ):
                    finish_node(child)
                    break
                tid = t_node.attrib.get("id", "")
                if len(inside) >= _USE_DEEPEST or tid in inside:
                    finish_node(None)
                    break
                cloned = clone_without_ids(t_node)
                if cloned is None:
                    finish_node(None)
                    break
                opened_any[0] = True
                inside.append(tid)
                wstack.append(["finalize", child, None])
                cur_groups += 1
                child = cloned
                c_tag = _strip_ns(child.tag)
                if c_tag == "use":
                    continue
                c_is_container = c_tag in ("g", "a", "switch", "svg")
                wstack.append(["children", child, iter(list(child)), [], cur_groups + (1 if c_is_container else 0), False, None])
                break
            elif tag == "textPath":
                bring_path(child)
                finish_node(child)
                break
            else:
                c_is_container = tag in ("g", "a", "switch", "svg")
                c_in_clip = tag == "clipPath"
                wstack.append(["children", child, iter(list(child)), [], cur_groups + (1 if c_is_container else 0), c_in_clip, None])
                break

    return opened_any[0]


def _box_opened_symbols(root: ET.Element) -> None:
    """Turn opened `<use>` `<symbol>` copies into `<svg>` or `<g>` after CSS
    re-resolution in `<use>` shadow trees, post-order so inner symbols settle
    before outer ones call `_asks_its_box`."""
    ns_prefix = f"{{{_SVG_NS}}}" if root.tag.startswith(f"{{{_SVG_NS}}}") else ""
    g_tag = f"{ns_prefix}g"
    svg_tag = f"{ns_prefix}svg"
    stack: list[tuple[ET.Element, bool]] = [(root, False)]
    while stack:
        node, done = stack.pop()
        if not done:
            stack.append((node, True))
            for c in reversed(list(node)):
                stack.append((c, False))
            continue
        if _USE_OPENED_ATTR not in node.attrib or len(node) != 1:
            continue
        copy_node = node[0]
        if _strip_ns(copy_node.tag) != "symbol":
            continue
        use_w = copy_node.attrib.get(_USE_WIDTH_ATTR)
        use_h = copy_node.attrib.get(_USE_HEIGHT_ATTR)
        sized = (
            use_w is not None
            or use_h is not None
            or "width" in copy_node.attrib
            or "height" in copy_node.attrib
        )
        has_box_attr = any(p in copy_node.attrib for p in ("viewBox", "x", "y"))
        cuts = _flatten_nested_svg_clips(copy_node.attrib, None)
        soft_cut = not has_box_attr and not sized and cuts
        boxed = has_box_attr or (sized and (cuts or _asks_its_box(copy_node)))
        copy_node.tag = svg_tag if boxed else g_tag
        if soft_cut:
            copy_node.attrib[_SOFT_VP_CLIP_ATTR] = ""
        if not boxed:
            copy_node.attrib.pop(_USE_WIDTH_ATTR, None)
            copy_node.attrib.pop(_USE_HEIGHT_ATTR, None)


def _update_keep_spaces(
    node: ET.Element,
    parent_keep: bool,
    parent_drop_ws: bool = False,
    in_text: bool = False,
) -> tuple[bool, bool]:
    """Update `(keep_spaces, drop_ws_only)` from `xml:space`, CSS `white-space`,
    and inline `style` `white-space` (mirroring Rust `foreign::take_named`).
    CSS `white-space` only applies on text elements (`text`, `tspan`, `textPath`,
    and `<a>` inside text); Chrome's UA `text { white-space: nowrap }` blocks
    CSS inheritance from non-text ancestors."""
    keep = parent_keep
    drop_ws = parent_drop_ws
    xml_space = node.attrib.get("{http://www.w3.org/XML/1998/namespace}space")
    if xml_space is None:
        xml_space = node.attrib.get("xml:space")
    if xml_space == "preserve":
        keep = True
        drop_ws = False
    elif xml_space == "default":
        keep = False
        drop_ws = False
    tag = _strip_ns(node.tag)
    if tag in ("text", "tspan", "textPath") or (tag == "a" and in_text):
        ws_attr = node.attrib.get("white-space")
        if ws_attr is not None:
            low_ws = _ascii_lower(_trim_svg_ws(ws_attr))
            if low_ws == "pre":
                keep = True
                drop_ws = False
            elif low_ws in ("pre-wrap", "break-spaces"):
                keep = True
                drop_ws = True
            elif low_ws in ("normal", "nowrap", "pre-line", "initial"):
                keep = False
                drop_ws = False
            elif low_ws in ("inherit", "unset", "revert"):
                keep = parent_keep
                drop_ws = parent_drop_ws
        # The CSS step has said it as an attribute; a style is asked only where that step did not run.
        style_raw = node.attrib.get("style") if ws_attr is None else None
        if style_raw is not None:
            for decl in style_raw.split(";"):
                colon = decl.find(":")
                if colon < 0:
                    continue
                if _ascii_lower(_trim_svg_ws(decl[:colon])) != "white-space":
                    continue
                v_ws = _ascii_lower(_trim_svg_ws(decl[colon + 1:]))
                if v_ws == "pre":
                    keep = True
                    drop_ws = False
                elif v_ws in ("pre-wrap", "break-spaces"):
                    keep = True
                    drop_ws = True
                elif v_ws in ("normal", "nowrap", "pre-line", "initial"):
                    keep = False
                    drop_ws = False
                elif v_ws in ("inherit", "unset", "revert"):
                    keep = parent_keep
                    drop_ws = parent_drop_ws
    return (keep, drop_ws)


def _is_our_text_transform(v: str) -> bool:
    """Whether `v` is an exact lowercase `text-transform` value this app writes."""
    if v == "none":
        return True
    toks = _split_svg_ws(v)
    if not toks or len(toks) > 3:
        return False
    n_case = 0
    n_fw = 0
    n_fsk = 0
    for t in toks:
        if t in ("uppercase", "lowercase", "capitalize"):
            n_case += 1
            if n_case > 1:
                return False
        elif t == "full-width":
            n_fw += 1
            if n_fw > 1:
                return False
        elif t == "full-size-kana":
            n_fsk += 1
            if n_fsk > 1:
                return False
        else:
            return False
    return True


def _is_our_text_style(style: str) -> bool:
    """Mirror Rust `kept::is_our_text_style`."""
    for part in style.split(";"):
        if ":" in part:
            p, v = part.split(":", 1)
        else:
            p, v = part, ""
        p = _trim_svg_ws(p)
        v = _trim_svg_ws(v)
        if (
            p == ""
            or p in ("inline-size", "mix-blend-mode")
            or (p == "text-transform" and _is_our_text_transform(v))
            or (p == "white-space" and v == "pre-wrap")
        ):
            continue
        return False
    return True


def _is_our_tspan_style(style: str) -> bool:
    """Mirror Rust `kept::is_our_tspan_style`: only our `text-transform` declaration."""
    saw = False
    for part in style.split(";"):
        if ":" in part:
            p, v = part.split(":", 1)
        else:
            p, v = part, ""
        p = _trim_svg_ws(p)
        if p == "":
            continue
        if p != "text-transform" or not _is_our_text_transform(_trim_svg_ws(v)):
            return False
        saw = True
    return saw


def _strip_css_only_xml_attrs(root: ET.Element, keep_text_transform: bool = False) -> None:
    """Strip XML presentation attributes that browsers recognize only in CSS
    (`mix-blend-mode`, `mask-mode`, and on foreign files `text-transform`) before
    `_apply_css_only` materializes `<style>` rules and inline `style` (Item 281)."""
    for node in root.iter():
        node.attrib.pop("mix-blend-mode", None)
        node.attrib.pop("isolation", None)
        node.attrib.pop("mask-mode", None)
        node.attrib.pop("text-decoration-style", None)
        node.attrib.pop("text-decoration-thickness", None)
        node.attrib.pop("white-space", None)
        node.attrib.pop("white-space-collapse", None)
        node.attrib.pop("overflow-x", None)
        node.attrib.pop("overflow-inline", None)
        node.attrib.pop("font-variant-caps", None)
        if not keep_text_transform:
            node.attrib.pop("text-transform", None)


def _is_number_with_unit(node: ET.Element, prop: str, unit: str) -> bool:
    raw = node.attrib.get(prop)
    if raw is None:
        return True
    if unit and not raw.endswith(unit):
        return False
    num = raw[:-len(unit)] if unit else raw
    return _settle_is_plain_float(num)


def _paints_as_we_do(node: ET.Element) -> bool:
    """Whether a text or a tspan says its paint in the form our own writer
    gives it: no `currentColor`, no word of CSS, no unit. Mirrors Rust
    `foreign::paints_as_we_do`."""
    def _our_paint(v: str) -> bool:
        return (
            v == "none"
            or (v.startswith("url(#") and not _paint_uses_current_color(v))
            or (v.startswith("rgb") and " " not in v and "%" not in v)
        )

    a = node.attrib
    dashes = a.get("stroke-dasharray", "none")
    return (
        all(_our_paint(a.get(p, "none")) for p in ("fill", "stroke"))
        and all(_is_number_with_unit(node, p, "") for p in (
            "fill-opacity", "stroke-width", "stroke-opacity", "stroke-miterlimit", "stroke-dashoffset"))
        and (dashes == "none" or all(_settle_is_plain_float(v) for v in dashes.split(",")))
        and a.get("stroke-linecap", "butt") in ("butt", "round", "square")
        and a.get("stroke-linejoin", "miter") in ("miter", "round", "bevel")
    )


def _our_tspans(root: ET.Element) -> bool:
    """Whether the tspans, a text's own or those along its path, say what they
    say as this app does (TSPAN.md): one beside the other and none in another,
    with no `style`, and a stroke's properties only beside a stroke."""
    held = [c for t in root if _strip_ns(t.tag) == "textPath" for c in t]
    for c in (*root, *held):
        if _strip_ns(c.tag) != "tspan":
            continue
        if not (
            _is_number_with_unit(c, "letter-spacing", "em")
            and _is_number_with_unit(c, "line-height", "")
            and (_is_number_with_unit(c, "baseline-shift", "pt") or _is_number_with_unit(c, "baseline-shift", ""))
            and _paints_as_we_do(c)
            and "style" not in c.attrib
            and "class" not in c.attrib
            and ("stroke" in c.attrib or not any(p in c.attrib for p in _SETTLE_STROKE_PROPS))
            and not any(_strip_ns(k.tag) in ("tspan", "a") for k in c)
        ):
            return False
    return True


def _text_has_places(node: ET.Element) -> bool:
    """Mirror Rust `lines::has_places`."""
    stack = list(node)
    while stack:
        c = stack.pop()
        ctag = _strip_ns(c.tag)
        if ctag == "tspan":
            if "x" in c.attrib or "y" in c.attrib or "dy" in c.attrib:
                return True
            stack.extend(c)
        elif ctag == "a":
            stack.extend(c)
    return False


def _settle_text_is_ours(
    node: ET.Element,
    here_named: dict[str, str],
    here_hidden: bool = False,
    here_ab: str | None = None,
) -> bool:
    """Mirror Rust `foreign::is_ours`: our own saved `<text>` keeps spaces."""
    if here_hidden or "visibility" in node.attrib or here_ab is not None or "alignment-baseline" in node.attrib:
        return False
    if not all(p in node.attrib for p in _SETTLE_FOUR):
        return False
    if not _paints_as_we_do(node):
        return False
    if "class" in node.attrib or _FOREIGN_TEXT_STYLE_ATTR in node.attrib:
        return False
    style = node.attrib.get("style")
    if style is not None and not _is_our_text_style(style):
        return False
    if "dominant-baseline" in here_named or "direction" in here_named or here_named.get("paint-order") == "stroke":
        return False
    has_tp = False
    stack = list(node)
    while stack:
        c = stack.pop()
        ctag = _strip_ns(c.tag)
        if ctag == "textPath":
            has_tp = True
            if (
                "visibility" in c.attrib
                or "dominant-baseline" in c.attrib
                or "alignment-baseline" in c.attrib
                or "baseline-shift" in c.attrib
                or "direction" in c.attrib
                or "text-anchor" in c.attrib
            ):
                return False
            stack.extend(c)
        elif ctag in ("tspan", "a"):
            if (
                "visibility" in c.attrib
                or "alignment-baseline" in c.attrib
                or "direction" in c.attrib
                or "text-anchor" in c.attrib
                or "dominant-baseline" in c.attrib
                or (ctag == "a" and "baseline-shift" in c.attrib)
            ):
                return False
            stack.extend(c)
    if has_tp and ("x" in node.attrib or "y" in node.attrib):
        return False
    if not (
        _is_number_with_unit(node, "x", "")
        and _is_number_with_unit(node, "y", "")
        and "dx" not in node.attrib
        and "dy" not in node.attrib
        and _is_number_with_unit(node, "letter-spacing", "em")
        and _is_number_with_unit(node, "line-height", "pt")
    ):
        return False
    return _our_tspans(node)


_SETTLE_GROUPS_OWN = frozenset({
    "id", "transform", "opacity", "mix-blend-mode", "isolation", "display",
    "inkscape:label", f"{{{_INKSCAPE_NS}}}label",
    "jas:locked", f"{{{_JAS_NS}}}locked",
})
_SPLIT_GROUPS_OWN = _SETTLE_GROUPS_OWN | frozenset({"clip-path", "mask"})
_SETTLE_CLOSEST = 0.25
_SETTLE_FARTHEST = 10.0
_SETTLE_GROUPS_KEEP = frozenset(_SETTLE_GROUPS_OWN) | frozenset(_CSS_TRANSFORM_PENDING_ATTRS)


def _round_half_away(v: float) -> float:
    return math.copysign(math.floor(abs(v) + 0.5), v)


def _ls_to_em(ls: tuple[str, float] | None, font: float) -> str:
    if ls is None or font <= 0.0:
        return ""
    kind, val = ls
    if kind == "px":
        return f"{_fmt(val / font)}em"
    return f"{_fmt(val / 100.0)}em"


class _SettleAbove:
    __slots__ = ("named", "wide", "tall", "font", "root_font", "root_vw", "root_vh", "keep_spaces", "drop_ws_only", "in_text", "hidden", "op_zero", "unit", "parent_tf", "ls", "in_clip", "clip_rule_evenodd", "overflow_clips", "isolated", "ab")

    def __init__(
        self,
        named: dict[str, str],
        wide: float,
        tall: float,
        font: float,
        keep_spaces: bool,
        hidden: bool,
        unit: float,
        root_font: float = 16.0,
        parent_tf=None,
        root_vw: float = 300.0,
        root_vh: float = 150.0,
        ls: tuple[str, float] | None = None,
        in_clip: bool = False,
        clip_rule_evenodd: bool = False,
        overflow_clips: bool = False,
        isolated: bool = False,
        ab: str | None = None,
        drop_ws_only: bool = False,
        in_text: bool = False,
        op_zero: bool = False,
    ) -> None:
        self.named = named
        self.wide = wide
        self.tall = tall
        self.font = font
        self.root_font = root_font
        self.root_vw = root_vw
        self.root_vh = root_vh
        self.keep_spaces = keep_spaces
        self.drop_ws_only = drop_ws_only
        self.in_text = in_text
        self.hidden = hidden
        self.op_zero = op_zero
        self.unit = unit
        self.parent_tf = parent_tf
        self.ls = ls
        self.in_clip = in_clip
        self.clip_rule_evenodd = clip_rule_evenodd
        self.overflow_clips = overflow_clips
        self.isolated = isolated
        self.ab = ab

    def clone(self) -> "_SettleAbove":
        return _SettleAbove(
            dict(self.named), self.wide, self.tall, self.font,
            self.keep_spaces, self.hidden, self.unit, self.root_font, self.parent_tf,
            self.root_vw, self.root_vh, self.ls, self.in_clip, self.clip_rule_evenodd,
            self.overflow_clips, self.isolated, self.ab,
            self.drop_ws_only, self.in_text, self.op_zero,
        )


class _SettlePlace:
    __slots__ = ("x", "y", "dx", "dy", "dom")

    def __init__(self, x: float | None = None, y: float | None = None,
                 dx: float = 0.0, dy: float = 0.0, dom: float = 0.0) -> None:
        self.x = x
        self.y = y
        self.dx = dx
        self.dy = dy
        self.dom = dom  # dominant-baseline shift applied to every absolute y in the text


class _SettleRun:
    __slots__ = ("attrs", "named", "text", "bare", "keep_spaces", "drop_ws_only", "at", "font", "hidden", "ab", "rot_ancestors")

    def __init__(
        self,
        attrs: dict[str, str],
        named: dict[str, str],
        text: str,
        bare: bool,
        keep_spaces: bool,
        at: _SettlePlace,
        font: float = 16.0,
        hidden: bool = False,
        ab: str | None = None,
        rot_ancestors: tuple[int, ...] = (),
        drop_ws_only: bool = False,
    ) -> None:
        self.attrs = attrs
        self.named = named
        self.text = text
        self.bare = bare
        self.keep_spaces = keep_spaces
        self.drop_ws_only = drop_ws_only
        self.at = at
        self.font = font
        self.hidden = hidden
        self.ab = ab
        self.rot_ancestors = rot_ancestors


class _SettleLine:
    __slots__ = ("x", "y", "runs")

    def __init__(self, x: float, y: float, runs: list[_SettleRun]) -> None:
        self.x = x
        self.y = y
        self.runs = runs


def _settle_remake_keep_pct(
    node: ET.Element,
    prop: str,
    font: float,
    root_font: float,
    root_vw: float = 300.0,
    root_vh: float = 150.0,
    *,
    non_negative: bool,
) -> None:
    """Resolve non-% length units on `prop` at this node while leaving valid `%`
    tokens intact so inherited percentages resolve against each painted element's
    own viewport diagonal (Row 724)."""
    raw = node.attrib.get(prop)
    if raw is None:
        return
    s = _trim_svg_ws(raw)
    if _ascii_lower(s) in _CSS_WIDE_KEYWORDS:
        return
    if s.endswith("%"):
        v = _parse_svg_number_strict(s[:-1])
        if v is None or (non_negative and v < 0.0):
            node.attrib.pop(prop, None)
        return
    if _is_css_calc(s) and "%" in s:
        if _eval_css_calc(s, mode="length", whole=100.0, font=font, root_font=root_font, root_vw=root_vw, root_vh=root_vh, allow_unitless=True, allow_pct=True) is None:
            node.attrib.pop(prop, None)
        return
    _settle_remake(
        node,
        prop,
        lambda t, f=font, rf=root_font, rvw=root_vw, rvh=root_vh, nn=non_negative: _flatten_svg_length_px(
            t, math.nan, f, rf, rvw, rvh, clamp_non_neg=nn
        ),
        non_negative=non_negative,
    )


def _add_lines(above: str | None, own: str) -> str:
    """The line words of ``own`` drawn over those of ``above``: a line that an
    element says stays under every letter inside it, whatever is said there (CSS
    Text Decoration 3, 2.1: "propagated"), so `none` takes nothing away.
    Mirrors Rust `foreign::add_lines`."""
    has = [w for w in (above or "").split() if w != "none"]
    says = [w for w in own.split() if w != "none"]
    if not has:
        return own
    if all(w in has for w in says):
        return " ".join(has)
    return " ".join(sorted({*has, *says}))


def _lines_said(node: ET.Element) -> str:
    """The lines ``node`` says itself, `none` where it says none or nothing readable."""
    said = _normalize_css_presentation_value("text-decoration", node.attrib.get("text-decoration", ""), allow_css_wide=False, is_css=False)
    return "none" if said is None else said


def _settle_say_lines(says: dict[str, str], here: _SettleAbove) -> None:
    """What a range of another program's text says of a line, as a range says it
    here, in place of the text's: its own with all of those round it, or nothing.
    Mirrors Rust `foreign::say_lines`."""
    own = _normalize_css_presentation_value("text-decoration", says.pop("text-decoration", ""), allow_css_wide=False, is_css=False)
    if own is not None and own != "none":
        says["text-decoration"] = here.named["text-decoration"]


def _settle_take_named(node: ET.Element, here: _SettleAbove) -> None:
    """Mirror Rust `foreign::take_named`: update font, space preservation,
    visibility, length-valued paint/stroke attrs, and inherited named props."""
    fs_v = _settle_plain_size(node, here.font, here.root_font, here.root_vw, here.root_vh)
    if fs_v is not None:
        here.font = fs_v
    if _strip_ns(node.tag) in ("text", "tspan", "textPath"):
        here.in_text = True
    here.keep_spaces, here.drop_ws_only = _update_keep_spaces(
        node, here.keep_spaces, here.drop_ws_only, here.in_text
    )
    raw_vis = node.attrib.get("visibility")
    if raw_vis is not None:
        vis_low = _ascii_lower(_trim_svg_ws(raw_vis))
        if vis_low in ("hidden", "collapse"):
            here.hidden = True
        elif vis_low in ("visible", "initial"):
            here.hidden = False
    raw_cr = node.attrib.get("clip-rule")
    if raw_cr is not None:
        cr_low = _ascii_lower(_trim_svg_ws(raw_cr))
        if cr_low == "evenodd":
            here.clip_rule_evenodd = True
        elif cr_low in ("nonzero", "initial"):
            here.clip_rule_evenodd = False
    diagonal = math.sqrt((here.wide * here.wide + here.tall * here.tall) / 2.0)
    font = here.font
    root_font = here.root_font
    root_vw = here.root_vw
    root_vh = here.root_vh
    for p in ("opacity", "fill-opacity", "stroke-opacity"):
        raw_op = node.attrib.get(p)
        if raw_op is not None:
            op_s = _trim_svg_ws(raw_op)
            if _ascii_lower(op_s) not in _CSS_WIDE_KEYWORDS:
                v = _parse_css_alpha(op_s)
                if v is None:
                    node.attrib.pop(p, None)
                else:
                    clamped = max(0.0, min(1.0, v))
                    if clamped != v or _parse_svg_number_strict(op_s) is None:
                        node.attrib[p] = _fmt_full(clamped)
    _settle_remake_keep_pct(node, "stroke-width", font, root_font, root_vw, root_vh, non_negative=True)
    def _read_ml(s: str) -> float | None:
        if _is_css_calc(s):
            v = _parse_css_number(s)
            return max(1.0, v) if v is not None else None
        return _parse_svg_number_strict(s)
    _settle_remake(node, "stroke-miterlimit", _read_ml, non_negative=True)
    _settle_remake_keep_pct(node, "stroke-dashoffset", font, root_font, root_vw, root_vh, non_negative=False)
    raw_da = node.attrib.get("stroke-dasharray")
    if raw_da is not None:
        da_s = _trim_svg_ws(raw_da)
        da_low = _ascii_lower(da_s)
        if da_low not in _CSS_WIDE_KEYWORDS and da_low != "none":
            toks = _split_comma_wsp(da_s)
            if not toks:
                node.attrib.pop("stroke-dasharray", None)
            else:
                resolved_da: list[str] = []
                valid_da = True
                changed_da = False
                for t in toks:
                    if t.endswith("%"):
                        v = _parse_svg_number_strict(t[:-1])
                        if v is None or v < 0.0:
                            valid_da = False
                            break
                        resolved_da.append(t)
                    elif _is_css_calc(t) and "%" in t:
                        if _eval_css_calc(t, mode="length", whole=100.0, font=font, root_font=root_font, root_vw=root_vw, root_vh=root_vh, allow_unitless=True, allow_pct=True) is None:
                            valid_da = False
                            break
                        resolved_da.append(t)
                    else:
                        v = _flatten_svg_length_px(t, math.nan, font, root_font, root_vw, root_vh, clamp_non_neg=True)
                        if v is None or v < 0.0:
                            valid_da = False
                            break
                        if any("a" <= _ascii_lower(c) <= "z" for c in t):
                            changed_da = True
                        resolved_da.append(_fmt_full(v))
                if valid_da:
                    if changed_da:
                        node.attrib["stroke-dasharray"] = " ".join(resolved_da)
                else:
                    node.attrib.pop("stroke-dasharray", None)
    raw_bs = node.attrib.get("baseline-shift")
    if raw_bs is not None:
        norm_bs = _normalize_css_presentation_value("baseline-shift", raw_bs, allow_css_wide=False, is_css=False)
        if norm_bs is None:
            node.attrib.pop("baseline-shift", None)
        else:
            node.attrib["baseline-shift"] = norm_bs
    raw_ab = node.attrib.get("alignment-baseline")
    if raw_ab is None:
        here.ab = None
    else:
        ab_low = _ascii_lower(_trim_svg_ws(raw_ab))
        if ab_low == "inherit":
            pass
        elif ab_low in ("auto", "baseline", "initial", "unset", "revert"):
            here.ab = None
        else:
            norm_ab = _normalize_css_presentation_value("alignment-baseline", raw_ab, allow_css_wide=False, is_css=False)
            here.ab = None if norm_ab in (None, "auto", "baseline") else norm_ab
    raw_fw = node.attrib.get("font-weight")
    if raw_fw is not None:
        fw_s = _trim_svg_ws(raw_fw)
        fw_low = _ascii_lower(fw_s)
        if _is_css_calc(fw_s):
            fw_num = _parse_css_font_weight_num(fw_s)
            if fw_num is None:
                node.attrib.pop("font-weight", None)
            else:
                node.attrib["font-weight"] = fw_num
        elif fw_low in ("bolder", "lighter"):
            parent_fw = _trim_svg_ws(here.named.get("font-weight", "normal"))
            p_low = _ascii_lower(parent_fw)
            if p_low == "bold":
                pw = 700.0
            elif p_low == "normal" or not p_low:
                pw = 400.0
            else:
                parsed_pw = _parse_svg_number_strict(parent_fw)
                pw = parsed_pw if (parsed_pw is not None and math.isfinite(parsed_pw)) else 400.0
            if fw_low == "bolder":
                if pw < 350.0:
                    res_fw = "400"
                elif pw < 550.0:
                    res_fw = "700"
                elif pw < 900.0:
                    res_fw = "900"
                else:
                    res_fw = parent_fw
            else:
                if pw < 100.0:
                    res_fw = parent_fw
                elif pw < 550.0:
                    res_fw = "100"
                elif pw < 750.0:
                    res_fw = "400"
                else:
                    res_fw = "700"
            node.attrib["font-weight"] = res_fw
    for p in (*_SETTLE_PAINT_PROPS, *_SETTLE_FONT_PROPS, "color"):
        raw = node.attrib.get(p)
        if raw is None:
            continue
        vs = _trim_svg_ws(raw)
        low = _ascii_lower(vs)
        if low in _SETTLE_TAKES:
            continue
        if low == "initial":
            if p != "text-decoration":
                here.named.pop(p, None)
        elif p == "color":
            if low != "currentcolor" and _is_valid_color_value(vs):
                here.named["color"] = (
                    _resolve_color_current_color(vs, here.named.get("color", "rgb(0,0,0)"))
                    if _color_uses_current_color(vs)
                    else vs
                )
        else:
            norm = _normalize_css_presentation_value(p, vs, allow_css_wide=False, is_css=False)
            if norm is None:
                continue
            here.named[p] = _add_lines(here.named.get(p), norm) if p == "text-decoration" else norm
    raw_ls = node.attrib.get("letter-spacing")
    if raw_ls is not None:
        ls_s = _trim_svg_ws(raw_ls)
        ls_low = _ascii_lower(ls_s)
        if ls_low in ("inherit", "unset", "revert"):
            pass
        elif ls_low in ("normal", "initial"):
            here.ls = None
        elif ls_s.endswith("%"):
            pct = _parse_svg_number_strict(ls_s[:-1])
            if pct is not None:
                here.ls = ("pct", pct) if pct != 0.0 else None
        else:
            px = _flatten_svg_length_px(ls_s, here.font, here.font, here.root_font, here.root_vw, here.root_vh)
            if px is not None:
                here.ls = ("px", px) if px != 0.0 else None


def _settle_points(v: float, here: _SettleAbove) -> str:
    return f"{_fmt(v * here.unit)}pt"


def _settle_below_baseline(name: str) -> float:
    return {
        "middle": 0.27,
        "central": 0.35,
        "mathematical": 0.5,
        "hanging": 0.75,
        "before-edge": 0.9,
        "text-before-edge": 0.9,
        "text-top": 0.9,
        "after-edge": -0.2,
        "text-after-edge": -0.2,
        "text-bottom": -0.2,
        "ideographic": -0.2,
    }.get(name, 0.0)


def _settle_take_part_opacity(node: ET.Element, here: _SettleAbove) -> None:
    """`opacity <= 0` on a `<tspan>`, `<a>`, or `<textPath>` hides its subtree
    independently of descendant `visibility: visible`."""
    raw_op = node.attrib.get("opacity")
    if raw_op is not None:
        op_v = _parse_svg_number_strict(_trim_svg_ws(raw_op))
        if op_v is not None and op_v <= 0.0:
            here.op_zero = True
            node.attrib.pop("opacity", None)


def _settle_take_place(
    node: ET.Element,
    here: _SettleAbove,
    before: _SettlePlace,
) -> _SettlePlace:
    def _read(prop: str, whole: float) -> float | None:
        raw = node.attrib.pop(prop, None)
        if raw is None:
            return None
        toks = _split_comma_wsp(raw)
        if not toks:
            return None
        return _flatten_svg_length_px(toks[0], whole, here.font, here.root_font, here.root_vw, here.root_vh)

    rx = _read("x", here.wide)
    ry = _read("y", here.tall)
    rdx = _read("dx", here.wide)
    rdy = _read("dy", here.tall)
    return _SettlePlace(
        x=rx if rx is not None else before.x,
        y=(ry + before.dom) if ry is not None else before.y,
        dx=rdx if rdx is not None else before.dx,
        dy=rdy if rdy is not None else before.dy,
        dom=before.dom,
    )


# Half the font height of Helvetica, Times, and Courier in Chrome 159 (40->23, 80->46, 120->69).
_SETTLE_BS_SUPER_SUB_RATIO = 0.575


def _settle_tspan_spacing(
    node: ET.Element,
    here: _SettleAbove,
    around: float,
    text_font: float,
    around_ls: tuple[str, float] | None,
) -> None:
    """Mirror Rust `foreign::tspan_spacing`."""
    ls_raw = node.attrib.pop("letter-spacing", None)
    if ls_raw is not None:
        ls_low = _ascii_lower(_trim_svg_ws(ls_raw))
        if ls_low in ("normal", "initial"):
            if around_ls is not None:
                node.attrib["letter-spacing"] = "0em"
        elif here.font > 0.0:
            ls_v = _flatten_svg_length_px(ls_raw, here.font, here.font, here.root_font, here.root_vw, here.root_vh)
            if ls_v is not None:
                node.attrib["letter-spacing"] = f"{_fmt(ls_v / here.font)}em"
    if "letter-spacing" not in node.attrib and here.font > 0.0 and here.ls is not None:
        ls_kind, ls_val = here.ls
        if ls_kind == "px" and (here.font != text_font or here.font != around):
            node.attrib["letter-spacing"] = f"{_fmt(ls_val / here.font)}em"
        elif ls_kind == "pct" and here.font != text_font:
            node.attrib["letter-spacing"] = f"{_fmt(ls_val / 100.0)}em"

    def _read_lh(s: str) -> float | None:
        if here.font <= 0.0:
            return None
        v = _resolve_line_height_px(s, here.font, here.root_font, here.root_vw, here.root_vh)
        return (v / here.font) if v is not None else None

    def _read_bs(s: str) -> float | None:
        if s == "super":
            return here.font * _SETTLE_BS_SUPER_SUB_RATIO
        if s == "sub":
            return -here.font * _SETTLE_BS_SUPER_SUB_RATIO
        v = _flatten_svg_length_px(s, here.font, here.font, here.root_font, here.root_vw, here.root_vh)
        return v if (v is not None and v != 0.0) else None

    _settle_remake(node, "line-height", _read_lh)
    _settle_remake(node, "baseline-shift", _read_bs)


def _settle_paint_of(named: dict[str, str], diagonal: float = math.nan, here: _SettleAbove | None = None) -> dict[str, str]:
    """Mirror Rust `foreign::paint_of`."""
    color = named.get("color", "rgb(0,0,0)")
    paint: dict[str, str] = {}
    for p in _SETTLE_PAINT_PROPS:
        v = named.get(p)
        if v is not None:
            if _paint_uses_current_color(v):
                paint[p] = _resolve_paint_current_color(v, color)
            else:
                known = here is not None and math.isfinite(diagonal)
                paint[p] = _resolve_stroke_pct(p, v, diagonal, here.font, here.root_font, here.root_vw, here.root_vh) if known else v
    paint.setdefault("fill", "rgb(0,0,0)")
    return paint


def _settle_ends_in_space(text: str, keep_spaces: bool) -> bool:
    """Whether a space that collapses vanishes right behind `text`. Behind a
    space, a tab or a line end that is kept as it is, it stays (CSS Text 3, 4.1.1)."""
    return not keep_spaces and _trim_svg_ws(text[-1]) == ""


def _merge_outer_says(says: dict[str, str], parent_outer: dict[str, str] | None, ours: bool) -> None:
    """Merge outer `<tspan>`/`<a>` looks into `says`. Nested `baseline-shift`s
    add in upward user px (canceling to absent when their sum is zero)."""
    if parent_outer is None:
        return
    if ours:
        for p, v in parent_outer.items():
            says.setdefault(p, v)
        return
    p_bs = parent_outer.get("baseline-shift")
    c_bs = says.get("baseline-shift")
    for p, v in parent_outer.items():
        if p != "baseline-shift":
            says.setdefault(p, v)
    if p_bs is not None and c_bs is not None:
        pv = _parse_svg_number_strict(p_bs)
        cv = _parse_svg_number_strict(c_bs)
        if pv is not None and cv is not None:
            comb = pv + cv
            if abs(comb) > 1e-6:
                says["baseline-shift"] = repr(comb)
            else:
                says.pop("baseline-shift", None)
    elif p_bs is not None:
        says["baseline-shift"] = p_bs


def _add_run_bs(r: _SettleRun, delta_up: float) -> None:
    """Add an upward user-px baseline offset into `r.attrs['baseline-shift']`."""
    if abs(delta_up) <= 1e-6 or r.text == "":
        return
    if "baseline-shift" in r.attrs:
        cur = _parse_svg_number_strict(r.attrs["baseline-shift"])
        if cur is not None:
            comb = cur + delta_up
            if abs(comb) > 1e-6:
                r.attrs["baseline-shift"] = repr(comb)
            else:
                r.attrs.pop("baseline-shift", None)
    else:
        r.attrs["baseline-shift"] = repr(delta_up)
        r.bare = False


def _apply_run_dom_baseline(runs: list[_SettleRun], base_dom_b: str | None, base_dom_dy: float) -> None:
    """Adjust each run's `baseline-shift` for the difference between its own
    `alignment-baseline` (when set) or `dominant-baseline` at its own
    `font-size` and the text's `base_dom_dy`."""
    for r in runs:
        if r.text == "":
            continue
        if r.ab is not None:
            run_dom_dy = _settle_below_baseline(r.ab) * r.font
        else:
            own_dom = r.named.get("dominant-baseline")
            run_dom_b = base_dom_b if (own_dom is None or own_dom == "auto") else own_dom
            run_dom_dy = (_settle_below_baseline(run_dom_b) * r.font) if run_dom_b is not None else 0.0
        _add_run_bs(r, base_dom_dy - run_dom_dy)


def _parse_rotate_tokens(raw: str | None) -> list[str] | None:
    if not raw:
        return None
    vals = _parse_svg_number_list(raw)
    if not vals:
        return None
    return [_fmt(v) for v in vals]


def _slice_rotate_tokens(tokens: list[str], start: int, count: int) -> str:
    if start >= len(tokens) - 1:
        return tokens[-1]
    if count <= 0:
        return tokens[start]
    return " ".join(tokens[start : min(len(tokens), start + count)])


def _resolve_run_rotates(
    runs: list[_SettleRun],
    rot_lists: list[list[str]],
    consumed: list[int],
) -> None:
    if not rot_lists:
        return
    for r in runs:
        if not r.rot_ancestors:
            continue
        n = len(r.text)
        if n > 0:
            active = r.rot_ancestors[-1]
            r.attrs["rotate"] = _slice_rotate_tokens(rot_lists[active], consumed[active], n)
            r.bare = False
            for aid in r.rot_ancestors:
                consumed[aid] += n


def _settle_gather_runs(
    holder: ET.Element,
    here: _SettleAbove,
    ours: bool,
    nxt: _SettlePlace,
    out: list[_SettleRun],
    kept_non_text: list[ET.Element],
    initial_outer: dict[str, str] | None = None,
    text_font_override: float | None = None,
    before_out: "_SettleRun | None" = None,
    rot_lists: list[list[str]] | None = None,
) -> None:
    """Iterative mirror of Rust `foreign::gather` (zero Python recursion)."""
    def _stream(el: ET.Element) -> list[tuple[str, object]]:
        items: list[tuple[str, object]] = []
        if el.text:
            items.append(("text", el.text))
        for ch in list(el):
            items.append(("elem", ch))
            if ch.tail:
                items.append(("text", ch.tail))
        return items

    text_font = here.font if text_font_override is None else text_font_override
    prev_run = next((r for r in reversed(out) if r.text), None) or before_out
    after_space = prev_run is None or _settle_ends_in_space(prev_run.text, prev_run.keep_spaces)
    # Frame: [outer_or_None, here, items, idx, is_root, before_len, emit_empty, says_if_empty, the place before it, rot_ancestors]
    stack: list[list] = [[initial_outer, here.clone(), _stream(holder), 0, True, len(out), False, None, None, ()]]
    while stack:
        top = stack[-1]
        items = top[2]
        if top[3] < len(items):
            kind, val = items[top[3]]
            top[3] += 1
            if kind == "text":
                text = val  # type: ignore[assignment]
                top_here: _SettleAbove = top[1]
                if not ours and not top_here.keep_spaces and after_space and _trim_svg_ws(text) == "":
                    # A collapsible blank after a space (or at start) vanishes:
                    # it takes no place and emits no empty tspan at any enclosing
                    # span frame (row 867).
                    for fr in stack:
                        fr[6] = False
                    continue
                after_space = _settle_ends_in_space(text, top_here.keep_spaces)
                at = _SettlePlace(nxt.x, nxt.y, nxt.dx, nxt.dy)
                nxt.x = None
                nxt.y = None
                nxt.dx = 0.0
                nxt.dy = 0.0
                outer = top[0]
                out.append(_SettleRun(
                    attrs=dict(outer) if outer is not None else {},
                    named=dict(top_here.named),
                    text=text,
                    bare=(outer is None or text == ""),
                    keep_spaces=top_here.keep_spaces,
                    at=at,
                    font=top_here.font,
                    hidden=top_here.hidden or top_here.op_zero,
                    ab=None if ours else top_here.ab,
                    rot_ancestors=top[9],
                    drop_ws_only=top_here.drop_ws_only,
                ))
            else:
                child = val  # type: ignore[assignment]
                if _ascii_lower(_trim_svg_ws(child.attrib.get("display", ""))) == "none":
                    # Preserve jas's own `<tspan display="none">&#10;</tspan>` line-end marker
                    # when an external editor stripped `jas:lines="placed"`.
                    is_line_end_mark = (
                        _strip_ns(child.tag) == "tspan"
                        and len(child.attrib) == 1
                        and len(child) == 0
                        and bool(child.text)
                        and all(ch == "\n" for ch in child.text)
                    )
                    if not is_line_end_mark:
                        continue
                ctag = _strip_ns(child.tag)
                if ctag in ("tspan", "a"):
                    link = ctag == "a"
                    top_here = top[1]
                    inner = top_here.clone()
                    before = _SettlePlace(nxt.x, nxt.y, nxt.dx, nxt.dy, nxt.dom)
                    _settle_take_named(child, inner)
                    if not ours:
                        _settle_take_part_opacity(child, inner)
                        _settle_tspan_spacing(
                            child,
                            inner,
                            top_here.font,
                            text_font,
                            top_here.ls,
                        )
                        if not link:
                            taken = _settle_take_place(child, inner, nxt)
                            nxt.x, nxt.y, nxt.dx, nxt.dy, nxt.dom = taken.x, taken.y, taken.dx, taken.dy, taken.dom
                    says = _settle_span_says(child, link, ours)
                    if not ours:
                        _settle_say_lines(says, inner)
                    child_rot: tuple[int, ...] = top[9]
                    if not ours and not link and rot_lists is not None:
                        own_rot = _parse_rotate_tokens(says.get("rotate"))
                        if own_rot is not None:
                            rid = len(rot_lists)
                            rot_lists.append(own_rot)
                            child_rot = child_rot + (rid,)
                    link_has_looks = link and bool(says)
                    parent_outer = top[0]
                    _merge_outer_says(says, parent_outer, ours)
                    parent_outer_none = parent_outer is None
                    next_outer = None if (link and not link_has_looks and parent_outer_none) else dict(says)
                    emit_empty = parent_outer_none and not link
                    stack.append([
                        next_outer, inner, _stream(child), 0, False,
                        len(out), emit_empty, says if emit_empty else None, before, child_rot,
                    ])
                else:
                    if top[4]:  # is_root
                        kept_non_text.append(child)
        else:
            done = stack.pop()
            # A span with no letter names no place for the next one.
            if done[8] is not None and len(out) == done[5]:
                nxt.x, nxt.y, nxt.dx, nxt.dy, nxt.dom = done[8].x, done[8].y, done[8].dx, done[8].dy, done[8].dom
            if done[6] and len(out) == done[5]:
                done_here: _SettleAbove = done[1]
                out.append(_SettleRun(
                    attrs=done[7] or {},
                    named=done_here.named,
                    text="",
                    bare=False,
                    keep_spaces=done_here.keep_spaces,
                    at=_SettlePlace(),
                    font=done_here.font,
                    hidden=done_here.hidden or done_here.op_zero,
                    drop_ws_only=done_here.drop_ws_only,
                ))


def _settle_fold_spaces_groups(groups: list[list[_SettleRun]], placed: bool, ours: bool = False) -> None:
    """Mirror Rust `foreign::fold_spaces` over one or more run groups."""
    after_space = True
    all_runs = [r for g in groups for r in g]
    alone = len(all_runs) == 1
    has_placed = any(
        r.at.x is not None or r.at.y is not None or r.at.dy != 0.0
        for r in all_runs
    )
    last_non_bare_ws = -1
    for idx, r in enumerate(all_runs):
        if not (r.bare and "\n" in r.text and _trim_svg_ws(r.text) == ""):
            last_non_bare_ws = idx
    for idx, r in enumerate(all_runs):
        if r.keep_spaces:
            if not ours and r.drop_ws_only and r.text != "" and _trim_svg_ws(r.text) == "":
                r.text = ""
            elif r.bare and not alone and not placed and "\n" in r.text and _trim_svg_ws(r.text) == "":
                if ours or has_placed or (idx > last_non_bare_ws and not _unread_has_decor(r.named.get("text-decoration"))):
                    r.text = ""
                else:
                    r.text = "".join(" " if ch in ("\n", "\r", "\t") else ch for ch in r.text)
            if r.text:
                after_space = False
            continue
        folded_chars: list[str] = []
        for ch in r.text:
            is_sp = ch in (" ", "\t", "\n", "\r")
            if not (is_sp and after_space):
                folded_chars.append(" " if is_sp else ch)
            after_space = is_sp
        folded = "".join(folded_chars)
        if folded == "" and r.text != "":
            r.bare = True
        r.text = folded
    for r in reversed(all_runs):
        if r.text:
            if not r.keep_spaces and r.text.endswith(" "):
                r.text = r.text[:-1]
                if r.text == "":
                    r.bare = True
            return


def _settle_fold_spaces(runs: list[_SettleRun], placed: bool, ours: bool = False) -> None:
    """Mirror Rust `foreign::fold_spaces` over gathered runs."""
    _settle_fold_spaces_groups([runs], placed, ours)


def _settle_lines_of(
    runs: list[_SettleRun],
    x: float,
    y: float,
    fallback_named: dict[str, str],
    keep_last_space: bool = False,
    drop_first_anchor: bool = False,
) -> list[_SettleLine]:
    """Mirror Rust `foreign::lines_of`."""
    lines: list[_SettleLine] = []
    now = y
    for r in runs:
        now = (r.at.y if r.at.y is not None else now) + r.at.dy
        if lines and r.at.x is None:
            line = lines[-1]
            if all(rr.text == "" for rr in line.runs):
                line.x += r.at.dx
                line.y = now
            else:
                up = line.y - now
                _add_run_bs(r, up)
            line.runs.append(r)
        else:
            lx = (r.at.x if r.at.x is not None else x) + r.at.dx
            lines.append(_SettleLine(lx, now, [r]))
    # Drop lines that hold only collapsible whitespace (e.g. a blank span with
    # its own `x` followed by another placed span, row 824 / row 867).
    lines = [
        l for l in lines
        if all(r.text == "" for r in l.runs)
        or any(r.text != "" and (r.keep_spaces or _trim_svg_ws(r.text) != "") for r in l.runs)
    ]
    last_idx = len(lines) - 1
    # The side of an edge space goes by the direction of the TEXT; a span's own
    # direction moves the line's anchor alone (`_visual_text_anchor`).
    is_rtl = fallback_named.get("direction") == "rtl"
    for i, line in enumerate(lines):
        while len(line.runs) > 1 and line.runs[-1].text == "" and not (line.runs[-1].keep_spaces and not is_rtl):
            line.runs.pop()
        while len(line.runs) > 1 and line.runs[0].text == "" and is_rtl:
            line.runs.pop(0)
        # Trailing blanks from a run with its own `y` on are a chunk of their own
        # that draws nothing: they go, so that they never stick to the chunk
        # before them (row 824 / row 867).
        while True:
            own = next((k for k in reversed(range(len(line.runs))) if line.runs[k].at.y is not None), 0)
            if own == 0 or any(_trim_svg_ws(r.text) != "" for r in line.runs[own:]):
                break
            del line.runs[own:]
        va = _visual_text_anchor(line.runs, fallback_named)
        # Words right behind a `<textPath>` with no place of their own go on with
        # its line: there is no edge before them, so no space changes sides.
        goes_on = drop_first_anchor and i == 0
        if not is_rtl or goes_on:
            if keep_last_space if i == last_idx else (not goes_on and va in ("middle", "end")):
                continue
            while line.runs and not line.runs[-1].keep_spaces:
                last = line.runs[-1]
                last.text = last.text.rstrip(" ")
                if last.text or len(line.runs) == 1:
                    break
                line.runs.pop()
        elif any(_trim_svg_ws(r.text) != "" for r in line.runs):
            # In RTL base direction, logical trailing spaces sit visually on the
            # LEFT and logical leading spaces sit visually on the RIGHT. Since
            # settling drops `direction="rtl"` and maps `text-anchor` to its
            # visual LTR equivalent, swap edge spaces accordingly (row 867). The
            # letter that the line has ends both loops.
            trail = lead = ""
            while True:
                last = line.runs[-1]
                stripped = last.text.rstrip(" ")
                if i == last_idx or va in ("", "middle") or last.keep_spaces:
                    trail = last.text[len(stripped):] + trail
                last.text = stripped
                if stripped:
                    break
                line.runs.pop()
            while True:
                first = line.runs[0]
                stripped = first.text.lstrip(" ")
                if va in ("middle", "end") or first.keep_spaces:
                    lead += first.text[:len(first.text) - len(stripped)]
                first.text = stripped
                if stripped:
                    break
                line.runs.pop(0)
            line.runs[0].text = trail + line.runs[0].text
            line.runs[-1].text += lead
    return lines


def _visual_text_anchor(runs: list[_SettleRun], fallback: dict[str, str]) -> str:
    """Effective visual `text-anchor` (`""`, `"middle"`, or `"end"`) for a text
    chunk (SVG 2 §11.5): determined by the first non-empty run (or `fallback`),
    with `direction: rtl` swapping `start` and `end`."""
    src = next((r.named for r in runs if r.text != ""), fallback)
    anchor = src.get("text-anchor") or ""
    if src.get("direction") == "rtl":
        if anchor == "end":
            return ""
        if anchor != "middle":
            return "end"
    return anchor if anchor in ("middle", "end") else ""


def _settle_join_lines(lines: list[_SettleLine], font: float, fallback_named: dict[str, str]) -> float | None:
    """Mirror Rust `foreign::join_lines` (using half-away-from-zero)."""
    if len(lines) < 2:
        return None
    first_anchor = _visual_text_anchor(lines[0].runs, fallback_named)
    if any(_visual_text_anchor(line.runs, fallback_named) != first_anchor for line in lines[1:]):
        return None
    steps = [lines[i + 1].y - lines[i].y for i in range(len(lines) - 1)]
    pitch = min(steps)
    if pitch <= 0.0 or pitch < _SETTLE_CLOSEST * font:
        return None
    for s in steps:
        n = _round_half_away(s / pitch)
        if n > _SETTLE_FARTHEST or abs(s - n * pitch) > 0.02 * pitch + 0.01:
            return None
    for i in range(len(lines) - 1):
        if abs(lines[i + 1].x - lines[i].x) > 0.5:
            return None
    first_paint = None
    for line in lines:
        for r in line.runs:
            if _trim_svg_ws(r.text):
                p = (r.hidden, _settle_paint_of(r.named))
                if first_paint is None:
                    first_paint = p
                elif p != first_paint:
                    return None
    joined = lines[0]
    for nxt, step in zip(lines[1:], steps):
        if joined.runs:
            last = joined.runs[-1]
            ends = int(_round_half_away(step / pitch))
            has = 0
            for ch in reversed(last.text):
                if ch == "\n":
                    has += 1
                else:
                    break
            if ends > has:
                last.text += "\n" * (ends - has)
        joined.runs.extend(nxt.runs)
    lines[:] = [joined]
    return pitch


_SETTLE_STROKE_PROPS = (
    "stroke", "stroke-width", "stroke-opacity", "stroke-linecap",
    "stroke-linejoin", "stroke-miterlimit", "stroke-dasharray", "stroke-dashoffset",
)
_SETTLE_STROKE_INITIALS = {
    "stroke-width": "1",
    "stroke-opacity": "1",
    "stroke-linecap": "butt",
    "stroke-linejoin": "miter",
    "stroke-miterlimit": "4",
    "stroke-dasharray": "none",
    "stroke-dashoffset": "0",
}


def _settle_fill_key(paint: dict[str, str]) -> tuple[str, str | None] | None:
    fl = paint["fill"]
    if _ascii_lower(_trim_svg_ws(fl)) == "none":
        return None
    return (fl, paint.get("fill-opacity"))


def _settle_stroke_key(paint: dict[str, str]) -> tuple[str | None, ...] | None:
    st = paint.get("stroke")
    if st is None or _ascii_lower(_trim_svg_ws(st)) == "none":
        return None
    return tuple(paint.get(p) for p in _SETTLE_STROKE_PROPS)


def _settle_write_text(
    node: ET.Element,
    text_path: ET.Element | None,
    here: _SettleAbove,
    runs: list[_SettleRun],
    ours: bool,
    kept_non_text: list[ET.Element],
    tspan_tag: str,
    drop_anchor: bool = False,
) -> None:
    """Mirror Rust `foreign::write_text`."""
    diagonal = math.sqrt((here.wide * here.wide + here.tall * here.tall) / 2.0)
    named = dict(here.named)
    def _run_paint(r: _SettleRun) -> dict[str, str]:
        rh = here.clone()
        rh.font = r.font
        return _settle_paint_of(r.named, diagonal, rh)
    if not ours and _ascii_lower(_trim_svg_ws(node.attrib.get("display", ""))) != "none":
        non_empty = [r for r in runs if r.text != ""]
        if (not non_empty and (here.hidden or here.op_zero)) or (non_empty and all(r.hidden for r in non_empty)):
            node.attrib[_CSS_HIDDEN_ATTR] = "1"
            node.attrib["display"] = "none"
        elif any(r.hidden for r in runs):
            td = named.get("text-decoration")
            push_td = td is not None and _ascii_lower(_trim_svg_ws(td)) not in ("", "none")
            if push_td:
                named.pop("text-decoration", None)
                node.attrib.pop("text-decoration", None)
            for r in runs:
                if r.hidden:
                    r.named = dict(r.named)
                    r.named["fill"] = "none"
                    r.named.pop("fill-opacity", None)
                    for p in _SETTLE_STROKE_PROPS:
                        r.named.pop(p, None)
                    r.named["stroke"] = "none"
                    r.attrs.pop("text-decoration", None)
                elif push_td and "text-decoration" not in r.attrs:
                    r.attrs["text-decoration"] = td
                    r.bare = False
    lined = any(
        w in ("underline", "overline", "line-through")
        for w in _split_svg_ws(_ascii_lower(named.get("text-decoration") or "").replace(",", " "))
    )
    if not ours and not lined:
        non_blank = [_run_paint(r) for r in runs if _trim_svg_ws(r.text)]
        if non_blank:
            if all(p == non_blank[0] for p in non_blank[1:]):
                first = non_blank[0]
                for p in (*_SETTLE_PAINT_PROPS, "color"):
                    if p in first:
                        named[p] = first[p]
                    else:
                        named.pop(p, None)
            else:
                fill_keys = [_settle_fill_key(p) for p in non_blank]
                if all(k == fill_keys[0] for k in fill_keys[1:]):
                    first = non_blank[0]
                    for p in ("fill", "fill-opacity", "fill-rule"):
                        if p in first:
                            named[p] = first[p]
                        else:
                            named.pop(p, None)
                stroke_keys = [_settle_stroke_key(p) for p in non_blank]
                if all(k == stroke_keys[0] for k in stroke_keys[1:]):
                    if stroke_keys[0] is None:
                        for p in _SETTLE_STROKE_PROPS:
                            named.pop(p, None)
                    else:
                        first = non_blank[0]
                        for p in _SETTLE_STROKE_PROPS:
                            if p in first:
                                named[p] = first[p]
                            else:
                                named.pop(p, None)
    if not ours:
        non_blank_po = [r.named.get("paint-order", "normal") for r in runs if not r.hidden and _trim_svg_ws(r.text)]
        if non_blank_po and all(po == non_blank_po[0] for po in non_blank_po):
            if non_blank_po[0] == "stroke":
                named["paint-order"] = "stroke"
            elif named.get("paint-order") == "stroke":
                named["paint-order"] = "normal"
    named.setdefault("fill", "rgb(0,0,0)")
    named.setdefault("stroke", "none")
    if not ours:
        text_paint = _settle_paint_of(named, diagonal, here)
        text_fk = _settle_fill_key(text_paint)
        text_sk = _settle_stroke_key(text_paint)
        for r in runs:
            rp = _run_paint(r)
            if _settle_fill_key(rp) == text_fk:
                r.attrs.pop("fill", None)
                r.attrs.pop("fill-opacity", None)
            else:
                if "fill" in rp:
                    r.attrs["fill"] = rp["fill"]
                op = rp.get("fill-opacity")
                if op is not None and _ascii_lower(rp.get("fill", "")) != "none":
                    r.attrs["fill-opacity"] = op
                else:
                    r.attrs.pop("fill-opacity", None)
                r.bare = False
            r_sk = _settle_stroke_key(rp)
            if r_sk == text_sk:
                for p in _SETTLE_STROKE_PROPS:
                    r.attrs.pop(p, None)
            elif r_sk is None:
                for p in _SETTLE_STROKE_PROPS:
                    r.attrs.pop(p, None)
                r.attrs["stroke"] = "none"
                r.bare = False
            else:
                for p in _SETTLE_STROKE_PROPS:
                    if p in rp:
                        r.attrs[p] = rp[p]
                    elif p in text_paint and p in _SETTLE_STROKE_INITIALS:
                        r.attrs[p] = _SETTLE_STROKE_INITIALS[p]
                    else:
                        r.attrs.pop(p, None)
                r.bare = False
    has_tspans = any(not r.bare for r in runs)
    holder = text_path if text_path is not None else node
    holder[:] = []
    for k in kept_non_text:
        k.tail = None
        holder.append(k)
    if has_tspans:
        holder.text = ""
        for r in runs:
            sp = ET.Element(tspan_tag, r.attrs)
            sp.text = r.text
            holder.append(sp)
    else:
        holder.text = "".join(r.text for r in runs)
    if not ours:
        named.pop("direction", None)
        va = "" if drop_anchor else _visual_text_anchor(runs, here.named)
        if va:
            named["text-anchor"] = va
        else:
            named.pop("text-anchor", None)
    _settle_write_named(node, named, _SETTLE_PAINT_PROPS, diagonal, here.font, here.root_font, here.root_vw, here.root_vh)
    _settle_write_named(node, named, _SETTLE_FONT_PROPS)


def _settle_bs_px(raw: str | None, here: _SettleAbove) -> float:
    """Resolve an SVG `baseline-shift` attribute value to upward user px."""
    if raw is None:
        return 0.0
    s = _ascii_lower(_trim_svg_ws(raw))
    if s in ("", "baseline", "initial", "inherit", "unset", "revert"):
        return 0.0
    if s == "super":
        return here.font * _SETTLE_BS_SUPER_SUB_RATIO
    if s == "sub":
        return -here.font * _SETTLE_BS_SUPER_SUB_RATIO
    v = _flatten_svg_length_px(s, here.font, here.font, here.root_font, here.root_vw, here.root_vh)
    return v if (v is not None and math.isfinite(v)) else 0.0


_SETTLE_SPAN_LOOKS = frozenset({
    "font-family", "font-size", "font-weight", "font-style",
    "font-variant", "letter-spacing", "line-height",
    "baseline-shift", "text-decoration", "text-transform",
    "text-rendering",
})


def _settle_span_says(span: ET.Element, link: bool, ours: bool) -> dict[str, str]:
    """What a `<tspan>` or a link says for its letters. A word that takes the value
    from above says nothing; `initial` says the first value of the property, or
    nothing where a span of ours has no word for it. A link says its looks alone."""
    says: dict[str, str] = {}
    for k, v in span.attrib.items():
        low = _ascii_lower(_trim_svg_ws(v))
        if k in _SETTLE_SPAN_LOOKS:
            if low == "initial":
                if k == "font-family":
                    says[k] = "sans-serif"
                elif k != "line-height" and k in _SETTLE_UNSAID:
                    says[k] = _SETTLE_UNSAID[k]
            elif low not in _SETTLE_TAKES:
                says[k] = v
        elif link:
            if k in ("xml:lang", "{http://www.w3.org/XML/1998/namespace}lang") and low not in _SETTLE_TAKES:
                says[k] = v
        elif ours or k not in ("direction", "text-anchor", "alignment-baseline"):
            says[k] = v
    return says


def _is_display_none(node: ET.Element) -> bool:
    return _ascii_lower(_trim_svg_ws(node.attrib.get("display", ""))) == "none"


def _textpath_links_set(node: ET.Element) -> set[int]:
    """Single O(N) iterative pass returning `id(el)` for `node` and any visible
    `<a>` descendant that holds a non-display:none `<textPath>` (never entering
    `<tspan>`)."""
    links_with_tp: set[int] = set()
    parent_of: dict[int, int] = {}
    stack: list[ET.Element] = [node]
    while stack:
        el = stack.pop()
        el_id = id(el)
        for ch in el:
            if _is_display_none(ch):
                continue
            ctag = _strip_ns(ch.tag)
            if ctag == "textPath":
                cur: int | None = el_id
                while cur is not None and cur not in links_with_tp:
                    links_with_tp.add(cur)
                    cur = parent_of.get(cur)
            elif ctag == "a":
                parent_of[id(ch)] = el_id
                stack.append(ch)
    return links_with_tp


def _text_is_single_plain_textpath(node: ET.Element) -> bool:
    """Whether a `<text>` holding a `<textPath>` has only one direct visible
    `<textPath>` and no sibling text, `<tspan>`, or `<a>`."""
    if node.text:
        return False
    tp_count = 0
    for ch in node:
        if ch.tail:
            return False
        if _is_display_none(ch):
            return False
        ctag = _strip_ns(ch.tag)
        if ctag == "textPath":
            tp_count += 1
            if tp_count > 1:
                return False
        elif ctag in ("tspan", "a"):
            return False
    return tp_count == 1


def _settle_apply_textpath_here(
    text_path: ET.Element,
    here: _SettleAbove,
    ours: bool,
    text_dom_b: str | None,
) -> tuple[float, str | None, float]:
    text_path.attrib.pop(_TEXTPATH_EXTRA_OFFSET_ATTR, None)
    tp_prev_font = here.font
    tp_own_ls_raw = text_path.attrib.get("letter-spacing")
    tp_own_ls = tp_own_ls_raw is not None and _trim_svg_ws(tp_own_ls_raw) not in _SETTLE_TAKES
    tp_own_lh_raw = text_path.attrib.get("line-height")
    tp_own_lh = tp_own_lh_raw is not None and _trim_svg_ws(tp_own_lh_raw) not in _SETTLE_TAKES
    _settle_take_named(text_path, here)
    if not ours:
        _settle_take_part_opacity(text_path, here)
    dom_b = here.named.pop("dominant-baseline", None)  # its own, or a link's round it
    if (not ours or tp_own_ls or here.font != tp_prev_font) and (here.ls is not None or "letter-spacing" in here.named):
        here.named["letter-spacing"] = _ls_to_em(here.ls, here.font)
    if tp_own_lh and "line-height" in here.named:
        lh_raw = here.named["line-height"]
        lh_px = _resolve_line_height_px(lh_raw, here.font, here.root_font, here.root_vw, here.root_vh)
        here.named["line-height"] = _settle_points(lh_px, here) if lh_px is not None else ""
    _settle_start_offset(text_path, here)
    if ours:
        return (0.0, None, 0.0)
    text_path.attrib.pop("alignment-baseline", None)
    # `auto` is the outer `<text>`'s baseline, whatever a link between them says.
    if dom_b is None or dom_b == "auto":
        dom_b = text_dom_b
    dom_b_dy = (_settle_below_baseline(dom_b) * here.font) if dom_b is not None else 0.0
    tp_bs_raw = text_path.attrib.pop("baseline-shift", None)
    tp_bs_px = _settle_bs_px(tp_bs_raw, here)
    return (-dom_b_dy + tp_bs_px, dom_b, dom_b_dy)


def _apply_textpath_baseline_shift(text_node: ET.Element, tp_shift_up: float, tp_here: _SettleAbove) -> None:
    if abs(tp_shift_up) > 1e-6:
        total_up = _settle_bs_px(text_node.attrib.get("baseline-shift"), tp_here) + tp_shift_up
        if abs(total_up) > 1e-6:
            text_node.attrib["baseline-shift"] = _settle_points(total_up, tp_here)
        else:
            text_node.attrib.pop("baseline-shift", None)


def _apply_textpath_runs_offsets(tp_node: ET.Element, tp_runs: list[_SettleRun], tp_x: float | None) -> None:
    now_dy = 0.0
    for r in tp_runs:
        now_dy += r.at.dy
        _add_run_bs(r, -now_dy)
    first_letter = next((i for i, r in enumerate(tp_runs) if _trim_svg_ws(r.text) != ""), None)
    if first_letter is not None and first_letter > 0:
        cut = next((i for i in range(first_letter, 0, -1) if tp_runs[i].text != "" and tp_runs[i].at.x is not None), None)
        if cut is not None:
            del tp_runs[:cut]
    first = next((r for r in tp_runs if r.text != ""), None)
    if first is not None:
        extra_px = (first.at.x if first.at.x is not None else (tp_x if tp_x is not None else 0.0)) + first.at.dx
        if abs(extra_px) > 1e-9:
            tp_node.attrib[_TEXTPATH_EXTRA_OFFSET_ATTR] = repr(extra_px)


def _textpath_end_user_units(text_path: ET.Element, unit: float) -> tuple[float, float] | None:
    """End point of a `<textPath>`'s path (after its own transform and `side`)
    in SVG user units: where SVG places words that follow `</textPath>` without
    `x`/`y`."""
    cmds = _text_path_commands(text_path)
    if not cmds:
        return None
    if text_path.attrib.get("side") == "right":
        cmds = _reverse_path_commands(cmds)
    cur: tuple[float, float] | None = None
    sub_start: tuple[float, float] | None = None
    for cmd in cmds:
        if isinstance(cmd, MoveTo):
            cur = (cmd.x, cmd.y)
            sub_start = cur
        elif isinstance(cmd, (LineTo, CurveTo, SmoothCurveTo, QuadTo, SmoothQuadTo, ArcTo)):
            cur = (cmd.x, cmd.y)
        elif isinstance(cmd, ClosePath):
            if sub_start is not None:
                cur = sub_start
    if cur is None:
        return None
    inv = (1.0 / unit) if unit > 0.0 else 1.0
    return (cur[0] * inv, cur[1] * inv)


def _settle_take_line_up(node: ET.Element, here: _SettleAbove) -> None:
    """The line of a whole text that :func:`_join_ranges` said round the ranges
    with none of their own is the text's again, and those ranges stand beside the
    others. Anything else is left as it is: a letter outside the ranges, a range
    that says nothing of a line, two different lines, or a line from outside.
    Mirrors Rust `foreign::take_line_up`."""
    on_a_path = len(node) == 1 and _strip_ns(node[0].tag) == "textPath" and not node.text and not node[0].tail
    holder = node[0] if on_a_path else node
    if holder.text or _trim_svg_ws(here.named.get("text-decoration", "none")) != "none":
        return
    line: str | None = None
    kids: list[ET.Element] = []
    for c in holder:
        said = c.attrib.get("text-decoration")
        if _strip_ns(c.tag) != "tspan" or c.tail or said is None:
            return
        if len(c) == 0 or len(c.attrib) > 1:
            kids.append(c)
            continue
        if c.text or said != (line or said) or any(
                _strip_ns(k.tag) != "tspan" or k.tail or "text-decoration" in k.attrib for k in c):
            return
        line = said
        kids.extend(c)
    if line is not None:
        holder[:] = kids
        here.named["text-decoration"] = line


def _settle_text(node: ET.Element, here: _SettleAbove, g_tag: str, text_tag: str, tspan_tag: str) -> None:
    """Single unified path for settling `<text>` elements, matching Rust
    `foreign::settle_text` step-for-step."""
    placed = (node.attrib.pop(f"{{{_JAS_NS}}}lines", None) is not None) or (node.attrib.pop("jas:lines", None) is not None)
    if placed:
        _take_places_away(node)
    _settle_take_line_up(node, here)
    links_with_tp = _textpath_links_set(node)
    has_tp = id(node) in links_with_tp
    ours = (
        _settle_text_is_ours(node, here.named, here.hidden, here.ab)
        and not _text_has_places(node)
        and (not has_tp or _text_is_single_plain_textpath(node))
    )
    node.attrib.pop(_FOREIGN_TEXT_STYLE_ATTR, None)
    if not ours:
        node.attrib.pop("alignment-baseline", None)
    here.keep_spaces = here.keep_spaces or ours or placed
    start = _SettlePlace()
    dom_dy = 0.0
    text_dom_b: str | None = None
    if not ours:
        start = _settle_take_place(node, here, start)
        if here.ls is not None or "letter-spacing" in here.named:
            here.named["letter-spacing"] = _ls_to_em(here.ls, here.font)
        if "line-height" in here.named:
            lh_raw = here.named["line-height"]
            lh_px = _resolve_line_height_px(lh_raw, here.font, here.root_font, here.root_vw, here.root_vh)
            here.named["line-height"] = _settle_points(lh_px, here) if lh_px is not None else ""
        text_dom_b = here.named.pop("dominant-baseline", None)
    raw_start_x = start.x
    raw_start_dx = start.dx
    raw_start_dy = start.dy
    if text_dom_b is not None:
        dom_dy = _settle_below_baseline(text_dom_b) * here.font
        start.dom = dom_dy
    x = start.x if start.x is not None else 0.0
    y = (start.y if start.y is not None else 0.0) + dom_dy
    start.x = None
    start.y = None
    orig_start_dy = start.dy
    rot_lists: list[list[str]] = []
    text_rot = None if ours else _parse_rotate_tokens(node.attrib.get("rotate"))
    has_multi_text_rot = text_rot is not None and len(text_rot) > 1
    if has_tp and ours:
        text_path = next(ch for ch in node if _strip_ns(ch.tag) == "textPath")
        _settle_apply_textpath_here(text_path, here, True, None)
        runs: list[_SettleRun] = []
        kept_non_text: list[ET.Element] = []
        _settle_gather_runs(text_path, here, True, start, runs, kept_non_text)
        _settle_fold_spaces(runs, placed, True)
        runs = [r for r in runs if not (r.bare and r.text == "")]
        _settle_write_text(node, text_path, here, runs, True, kept_non_text, tspan_tag)
        return
    if has_tp:
        def _stream(el: ET.Element) -> list[tuple[str, object]]:
            items: list[tuple[str, object]] = []
            if el.text:
                items.append(("text", el.text))
            for ch in list(el):
                items.append(("elem", ch))
                if ch.tail:
                    items.append(("text", ch.tail))
            return items

        def _run_has_letters(r: _SettleRun) -> bool:
            return (_trim_svg_ws(r.text) != "") or (r.keep_spaces and "\n" not in r.text)

        def _runs_of(s: list) -> list[_SettleRun]:
            return s[1] if s[0] == "text" else s[3]

        def _last_run() -> "_SettleRun | None":
            return next((r for s in reversed(segments) for r in reversed(_runs_of(s)) if r.text), None)

        text_font = here.font
        kept_non_text = []
        # Each segment: ["text", runs] or ["tp", tp_node, tp_here, tp_runs, tp_kept, end_pt, tp_x, tp_shift_up]
        segments: list[list] = []
        cur_runs: list[_SettleRun] = []
        nxt = start
        seen_letters = False
        # Frame: [outer_or_None, cur_here, items, idx, is_root]
        stack: list[list] = [[None, here.clone(), _stream(node), 0, True]]
        while stack:
            top = stack[-1]
            items = top[2]
            if top[3] >= len(items):
                stack.pop()
                continue
            kind, val = items[top[3]]
            top[3] += 1
            if kind == "text":
                txt = val  # type: ignore[assignment]
                top_here: _SettleAbove = top[1]
                letters = (_trim_svg_ws(txt) != "") or (top_here.keep_spaces and "\n" not in txt)
                if letters:
                    seen_letters = True
                    at = _SettlePlace(nxt.x, nxt.y, nxt.dx, nxt.dy)
                    nxt.x = None
                    nxt.y = None
                    nxt.dx = 0.0
                    nxt.dy = 0.0
                else:
                    at = _SettlePlace()
                outer = top[0]
                cur_runs.append(_SettleRun(
                    attrs=dict(outer) if outer is not None else {},
                    named=dict(top_here.named),
                    text=txt,
                    bare=outer is None,
                    keep_spaces=top_here.keep_spaces,
                    at=at,
                    font=top_here.font,
                    hidden=top_here.hidden or top_here.op_zero,
                    ab=top_here.ab,
                    drop_ws_only=top_here.drop_ws_only,
                ))
            else:
                child = val  # type: ignore[assignment]
                if _is_display_none(child):
                    continue
                ctag = _strip_ns(child.tag)
                if ctag == "textPath":
                    if cur_runs:
                        segments.append(["text", cur_runs])
                        cur_runs = []
                    tp_here = top[1].clone()
                    tp_shift_up, tp_dom_b, tp_dom_dy = _settle_apply_textpath_here(child, tp_here, False, text_dom_b)
                    if top[0] is not None and "baseline-shift" in top[0]:
                        outer_bs = _parse_svg_number_strict(top[0]["baseline-shift"])
                        if outer_bs is not None:
                            tp_shift_up += outer_bs
                    tp_runs: list[_SettleRun] = []
                    tp_kept: list[ET.Element] = []
                    if seen_letters:
                        tp_x: float | None = None
                        tp_place = _SettlePlace()
                    else:
                        tp_x = raw_start_x
                        tp_place = _SettlePlace(None, None, raw_start_dx, raw_start_dy)
                    _settle_gather_runs(
                        child, tp_here, False, tp_place, tp_runs, tp_kept,
                        before_out=_last_run(), rot_lists=rot_lists,
                    )
                    # A last blank with an `x` of its own begins a new place: it is
                    # no part of the line on the path, which would move by it.
                    while (
                        len(tp_runs) > 1
                        and not tp_runs[-1].keep_spaces
                        and tp_runs[-1].at.x is not None
                        and _trim_svg_ws(tp_runs[-1].text) == ""
                    ):
                        tp_runs.pop()
                    end_pt = _textpath_end_user_units(child, here.unit)
                    if any(_run_has_letters(r) for r in tp_runs):  # drawn or not
                        seen_letters = True
                    segments.append(["tp", child, tp_here, tp_runs, tp_kept, end_pt, tp_x, tp_shift_up, tp_dom_b, tp_dom_dy])
                    if end_pt is not None:
                        nxt = _SettlePlace(dom=dom_dy)
                elif id(child) in links_with_tp:
                    top_here = top[1]
                    inner = top_here.clone()
                    _settle_take_named(child, inner)
                    _settle_take_part_opacity(child, inner)
                    _settle_tspan_spacing(
                        child,
                        inner,
                        top_here.font,
                        text_font,
                        top_here.ls,
                    )
                    says = _settle_span_says(child, True, False)
                    _settle_say_lines(says, inner)
                    parent_outer = top[0]
                    _merge_outer_says(says, parent_outer, False)
                    next_outer = None if (not says and parent_outer is None) else dict(says)
                    stack.append([next_outer, inner, _stream(child), 0, False])
                elif ctag in ("tspan", "a"):
                    prev_len = len(cur_runs)
                    tmp = ET.Element(text_tag)
                    child.tail = None
                    tmp.append(child)
                    _settle_gather_runs(
                        tmp, top[1], False, nxt, cur_runs, [],
                        initial_outer=top[0], text_font_override=text_font,
                        before_out=_last_run(), rot_lists=rot_lists,
                    )
                    if not seen_letters and any(_run_has_letters(r) for r in cur_runs[prev_len:]):
                        seen_letters = True
                else:
                    if top[4]:
                        kept_non_text.append(child)
        if cur_runs:
            segments.append(["text", cur_runs])

        # Drop missing/empty-path <textPath> before folding when other live
        # content sits beside it, so surrounding spaces fold as if absent.
        def _seg_live(s: list) -> bool:
            if s[0] == "text":
                return any(_trim_svg_ws(r.text) != "" for r in s[1])
            return s[5] is not None and any(r.text != "" for r in s[3])

        if any(_seg_live(s) for s in segments):
            segments = [s for s in segments if not (s[0] == "tp" and s[5] is None)]

        _settle_fold_spaces_groups([_runs_of(s) for s in segments], placed)
        for s in segments:
            if s[0] == "text":
                s[1] = [r for r in s[1] if not (r.bare and r.text == "")]
            else:
                s[3] = [r for r in s[3] if not (r.bare and r.text == "")]

        if any(_seg_live(s) for s in segments):
            filtered: list[list] = []
            for s in segments:
                if s[0] == "tp" and not any(r.text != "" for r in s[3]):
                    continue
                if s[0] == "text" and filtered and filtered[-1][0] == "text":
                    filtered[-1][1].extend(s[1])
                else:
                    filtered.append(s)
            segments = filtered

        has_remaining_tp = any(s[0] == "tp" for s in segments)
        segments = [
            s for s in segments
            if s[0] == "tp" or (
                s[1] and (
                    not has_remaining_tp
                    or any(_trim_svg_ws(r.text) != "" for r in s[1])
                )
            )
        ]

        if not segments:
            _settle_write_text(node, None, here, [], False, kept_non_text, tspan_tag)
            return
        if len(segments) == 1 and segments[0][0] == "tp":
            _, tp_node, tp_here, tp_runs, tp_kept, _, tp_x, tp_shift_up, tp_dom_b, tp_dom_dy = segments[0]
            _resolve_run_rotates(tp_runs, rot_lists, [0] * len(rot_lists))
            _apply_run_dom_baseline(tp_runs, tp_dom_b, tp_dom_dy)
            _apply_textpath_runs_offsets(tp_node, tp_runs, tp_x)
            _apply_textpath_baseline_shift(node, tp_shift_up, tp_here)
            node.text = ""
            node[:] = []
            for k in kept_non_text:
                k.tail = None
                node.append(k)
            tp_node.tail = None
            node.append(tp_node)
            _settle_write_text(node, tp_node, tp_here, tp_runs, False, tp_kept, tspan_tag)
            return
        if len(segments) == 1 and segments[0][0] == "text":
            runs = segments[0][1]
        else:
            each = {k: v for k, v in node.attrib.items() if k not in _SETTLE_GROUPS_KEEP}
            node.tag = g_tag
            node.attrib = {k: v for k, v in node.attrib.items() if k in _SETTLE_GROUPS_KEEP}
            node.text = ""
            node[:] = []
            cur_x, cur_y = x, y
            own_y = y
            applied_start_dy = False
            after_tp = False
            rot_consumed = [0] * len(rot_lists)
            text_rot_consumed = 0
            for si, s in enumerate(segments):
                if s[0] == "text":
                    seg_runs = s[1]
                    keep_last_space = si + 1 < len(segments)
                    goes_on = False
                    if not after_tp:
                        applied_start_dy = True
                        for r in seg_runs:
                            own_y = (r.at.y if r.at.y is not None else own_y) + r.at.dy
                    else:
                        first_idx = next(i for i, r in enumerate(seg_runs) if r.text != "")
                        lettered = next((i for i, r in enumerate(seg_runs) if _run_has_letters(r)), first_idx)
                        placed_at = next((i for i in (lettered, first_idx) if seg_runs[i].at.x is not None), None)
                        goes_on = placed_at is None
                        if placed_at is not None:
                            seg_runs = seg_runs[placed_at:]
                        first_anchored = goes_on and seg_runs[first_idx].at.y is None
                        for ri, r in enumerate(seg_runs):
                            prev_y = own_y
                            own_y = (r.at.y if r.at.y is not None else own_y) + r.at.dy
                            if first_anchored and ri == first_idx:
                                r.at.dx = 0.0
                                r.at.dy = 0.0
                            elif r.at.x is not None and r.at.y is None:
                                r.at.y = prev_y
                    _apply_run_dom_baseline(seg_runs, text_dom_b, dom_dy)
                    lines = _settle_lines_of(
                        seg_runs, cur_x, cur_y, here.named,
                        keep_last_space=keep_last_space,
                        drop_first_anchor=goes_on,
                    )
                    for line in lines:
                        _resolve_run_rotates(line.runs, rot_lists, rot_consumed)
                    seg_here = here.clone()
                    pitch = None if has_multi_text_rot else _settle_join_lines(lines, seg_here.font, seg_here.named)
                    if pitch is not None:
                        seg_here.named["line-height"] = _settle_points(pitch, seg_here)
                    for li, line in enumerate(lines):
                        t_el = ET.Element(text_tag, dict(each))
                        t_el.attrib["x"] = repr(line.x)
                        t_el.attrib["y"] = repr(line.y)
                        if has_multi_text_rot and text_rot is not None:
                            n_ch = sum(len(r.text) for r in line.runs)
                            t_el.attrib["rotate"] = _slice_rotate_tokens(text_rot, text_rot_consumed, n_ch)
                            text_rot_consumed += n_ch
                        _settle_write_text(
                            t_el, None, seg_here, line.runs, False, [], tspan_tag,
                            drop_anchor=goes_on and li == 0,
                        )
                        node.append(t_el)
                else:
                    _, tp_node, tp_here, tp_runs, tp_kept, end_pt, tp_x, tp_shift_up, tp_dom_b, tp_dom_dy = s
                    if not applied_start_dy:
                        own_y += orig_start_dy
                        applied_start_dy = True
                    _resolve_run_rotates(tp_runs, rot_lists, rot_consumed)
                    _apply_run_dom_baseline(tp_runs, tp_dom_b, tp_dom_dy)
                    _apply_textpath_runs_offsets(tp_node, tp_runs, tp_x)
                    t_el = ET.Element(text_tag, dict(each))
                    if has_multi_text_rot and text_rot is not None:
                        n_ch = sum(len(r.text) for r in tp_runs)
                        t_el.attrib["rotate"] = _slice_rotate_tokens(text_rot, text_rot_consumed, n_ch)
                        text_rot_consumed += n_ch
                    _apply_textpath_baseline_shift(t_el, tp_shift_up, tp_here)
                    tp_node.tail = None
                    t_el.append(tp_node)
                    _settle_write_text(t_el, tp_node, tp_here, tp_runs, False, tp_kept, tspan_tag)
                    node.append(t_el)
                    if end_pt is not None:
                        cur_x = end_pt[0]
                        cur_y = end_pt[1] + dom_dy
                        after_tp = True
            for k in kept_non_text:
                k.tail = None
                node.append(k)
            return
    else:
        runs = []
        kept_non_text = []
        _settle_gather_runs(node, here, ours, start, runs, kept_non_text, rot_lists=rot_lists)
        _settle_fold_spaces(runs, placed, ours)
        runs = [r for r in runs if not (r.bare and r.text == "")]
        if ours:
            _settle_write_text(node, None, here, runs, True, kept_non_text, tspan_tag)
            return
    _apply_run_dom_baseline(runs, text_dom_b, dom_dy)
    lines = _settle_lines_of(runs, x, y, here.named)
    rot_consumed = [0] * len(rot_lists)
    for line in lines:
        _resolve_run_rotates(line.runs, rot_lists, rot_consumed)
    pitch = None if has_multi_text_rot else _settle_join_lines(lines, here.font, here.named)
    if pitch is not None:
        here.named["line-height"] = _settle_points(pitch, here)
    if len(lines) <= 1:
        line = lines[0] if lines else _SettleLine(x, y, [])
        node.attrib["x"] = repr(line.x)
        node.attrib["y"] = repr(line.y)
        _settle_write_text(node, None, here, line.runs, False, kept_non_text, tspan_tag)
        return
    each = {k: v for k, v in node.attrib.items() if k not in _SETTLE_GROUPS_KEEP}
    node.tag = g_tag
    node.attrib = {k: v for k, v in node.attrib.items() if k in _SETTLE_GROUPS_KEEP}
    node.text = ""
    node[:] = []
    text_rot_consumed = 0
    for line in lines:
        t_el = ET.Element(text_tag, dict(each))
        t_el.attrib["x"] = repr(line.x)
        t_el.attrib["y"] = repr(line.y)
        if has_multi_text_rot and text_rot is not None:
            n_ch = sum(len(r.text) for r in line.runs)
            t_el.attrib["rotate"] = _slice_rotate_tokens(text_rot, text_rot_consumed, n_ch)
            text_rot_consumed += n_ch
        _settle_write_text(t_el, None, here, line.runs, False, [], tspan_tag)
        node.append(t_el)
    for k in kept_non_text:
        k.tail = None
        node.append(k)


def _settle_node(
    root: ET.Element,
    root_w: float,
    root_h: float,
    init_font: float,
    init_hidden: bool,
    init_named: dict[str, str],
    is_root: bool,
    soft_depth: int,
    init_keep_spaces: bool = False,
    root_font: float = 16.0,
    init_parent_tf=None,
    root_vw: float = 300.0,
    root_vh: float = 150.0,
) -> None:
    """Iterative foreign-SVG settling walk matching Rust `foreign::settle_node`."""
    import copy as _copy

    ns_prefix = f"{{{_SVG_NS}}}" if root.tag.startswith(f"{{{_SVG_NS}}}") else ""
    g_tag = f"{ns_prefix}g"
    svg_tag = f"{ns_prefix}svg"
    text_tag = f"{ns_prefix}text"
    tspan_tag = f"{ns_prefix}tspan"
    unit = _USER_UNIT_SCALE

    # Stack items: (is_exit, node, is_node_root, in_text, above, move_after)
    stack: list[tuple[bool, ET.Element, bool, bool, _SettleAbove, bool]] = [
        (False, root, is_root, False, _SettleAbove(init_named, root_w, root_h, init_font, init_keep_spaces, init_hidden, unit, root_font, init_parent_tf, root_vw, root_vh), False)
    ]
    pending_bbox: list[tuple[ET.Element, _SettleAbove, bool]] = []
    while stack:
        is_exit, node, is_node_root, in_text, above, move_after = stack.pop()
        if is_exit:
            pending_bbox.append((node, above, move_after))
            continue
        while True:
            here = above.clone()
            if _CLIP_SKIP_ATTR in node.attrib:
                here.in_clip = False
            if here.in_clip:
                node.attrib.pop("mask", None)
                node.attrib.pop("mask-mode", None)
                node.attrib.pop("jas:mask", None)
                node.attrib.pop(f"{{{_JAS_NS}}}mask", None)
            _settle_take_named(node, here)

            local = _strip_ns(node.tag)
            node_sm = _flatten_parse_style_map(node.attrib["style"]) if "style" in node.attrib else None
            ov_raw = _flatten_attr_or_style(node.attrib, node_sm, "overflow")
            ov_low = _ascii_lower(_trim_svg_ws(ov_raw)) if ov_raw is not None else ""
            if ov_low == "inherit":
                pass  # inherit above.overflow_clips
            else:
                ov_parsed = _flatten_overflow_clips(ov_raw)
                if ov_parsed is not None:
                    here.overflow_clips = ov_parsed
                else:
                    here.overflow_clips = (local == "svg" and not is_node_root)
            iso_raw = _flatten_attr_or_style(node.attrib, node_sm, "isolation")
            iso_low = _ascii_lower(_trim_svg_ws(iso_raw)) if iso_raw is not None else ""
            if iso_low == "inherit":
                if above.isolated:
                    node.attrib["isolation"] = "isolate"
                else:
                    node.attrib.pop("isolation", None)
                here.isolated = above.isolated
            elif iso_low == "isolate":
                here.isolated = True
            else:
                here.isolated = False
                if iso_raw is not None and iso_low in ("auto", "initial", "unset", "revert"):
                    node.attrib.pop("isolation", None)
            next_parent_tf = _node_inherited_transform_value(node, here.font, here.parent_tf, is_root=is_node_root)
            opened = node.attrib.pop(_USE_OPENED_ATTR, None)
            if (
                opened == ""
                and len(node) == 1
                and node[0].attrib.pop(_SOFT_VP_CLIP_ATTR, None) is not None
            ):
                if soft_depth < 8 and here.wide > 0.0 and here.tall > 0.0:
                    probe = _copy.deepcopy(node[0])
                    _settle_node(
                        probe, here.wide, here.tall, here.font, here.hidden, here.named,
                        False, soft_depth + 1, here.keep_spaces, here.root_font, next_parent_tf,
                        here.root_vw, here.root_vh,
                    )
                    if _soft_symbol_crosses_viewport(probe, here.wide, here.tall):
                        node[0].tag = svg_tag
            needs_bbox = not is_node_root and _node_needs_bbox_transform(node, here.parent_tf)
            is_use_place = local == "use" or opened == ""
            if not is_node_root and local not in _SETTLE_SHAPES and local != "text" and not needs_bbox:
                _settle_transform(node, here.wide, here.tall, here.font, here.unit, here.root_font, here.parent_tf, here.root_vw, here.root_vh)
            if is_use_place and not needs_bbox:
                _move_to_place(node, here.wide, here.tall, here.font, here.root_font, here.root_vw, here.root_vh)
            if opened is not None:
                if len(node) == 1:
                    only_ch = node[0]
                    only_sm = _flatten_parse_style_map(only_ch.attrib["style"]) if "style" in only_ch.attrib else None
                    only_ov = _flatten_attr_or_style(only_ch.attrib, only_sm, "overflow")
                    if only_ov is not None and _ascii_lower(_trim_svg_ws(only_ov)) == "inherit":
                        only_ch.attrib["overflow"] = "hidden" if here.overflow_clips else "visible"
                    only_iso = _flatten_attr_or_style(only_ch.attrib, only_sm, "isolation")
                    if only_iso is not None and _ascii_lower(_trim_svg_ws(only_iso)) == "inherit":
                        only_ch.attrib["isolation"] = "isolate" if here.isolated else "auto"
                node.attrib[_USE_OPENED_ATTR] = "placed"
                if _fold_into_only_child(node, here.font, here.root_font, here.root_vw, here.root_vh):
                    continue
                node.attrib.pop(_USE_OPENED_ATTR, None)
            break

        if here.hidden and (local in _SETTLE_SHAPES or local == "use"):
            if _ascii_lower(_trim_svg_ws(node.attrib.get("display", ""))) != "none":
                node.attrib[_CSS_HIDDEN_ATTR] = "1"
            node.attrib["display"] = "none"

        outer_wide, outer_tall = here.wide, here.tall
        if not is_node_root:
            if local == "a" and not in_text:
                node.tag = g_tag
            elif local == "switch":
                node.tag = g_tag
                chosen = _flatten_first_drawn(list(node))
                node[:] = [chosen] if chosen is not None else []
            elif local == "svg":
                vp_tf, child_w, child_h, vp_clip = _flatten_inner_svg_viewport(node.attrib, here.wide, here.tall, here.font, here.root_font, here.root_vw, here.root_vh)
                node.attrib.pop(_USE_WIDTH_ATTR, None)
                node.attrib.pop(_USE_HEIGHT_ATTR, None)
                clips = here.overflow_clips
                node.tag = g_tag
                here.wide, here.tall = child_w, child_h
                if vp_tf is not None:
                    outer = _trim_svg_ws(node.attrib.get("transform") or "")
                    node.attrib["transform"] = f"{outer} {vp_tf}" if outer else vp_tf
                if clips:
                    if vp_clip is not None:
                        node.attrib[_VP_CLIP_ATTR] = f"{vp_clip[0]!r} {vp_clip[1]!r} {vp_clip[2]!r} {vp_clip[3]!r}"
                    else:
                        node.attrib[_VP_CLIP_ATTR] = "empty"
                else:
                    node.attrib.pop(_VP_CLIP_ATTR, None)
            elif local in ("linearGradient", "radialGradient", "mask"):
                _settle_place(node, local, here)
            elif local == "image":
                _settle_remake(node, "x", lambda s, w=here.wide, f=here.font, rf=here.root_font, rvw=here.root_vw, rvh=here.root_vh: _flatten_svg_length_px(s, w, f, rf, rvw, rvh))
                _settle_remake(node, "width", lambda s, w=here.wide, f=here.font, rf=here.root_font, rvw=here.root_vw, rvh=here.root_vh: _flatten_svg_length_px(s, w, f, rf, rvw, rvh, clamp_non_neg=True))
                _settle_remake(node, "y", lambda s, h=here.tall, f=here.font, rf=here.root_font, rvw=here.root_vw, rvh=here.root_vh: _flatten_svg_length_px(s, h, f, rf, rvw, rvh))
                _settle_remake(node, "height", lambda s, h=here.tall, f=here.font, rf=here.root_font, rvw=here.root_vw, rvh=here.root_vh: _flatten_svg_length_px(s, h, f, rf, rvw, rvh, clamp_non_neg=True))
            elif local == "text":
                _settle_text(node, here, g_tag, text_tag, tspan_tag)
                _settle_transform(node, here.wide, here.tall, here.font, here.unit, here.root_font, here.parent_tf, here.root_vw, here.root_vh)
                _settle_apply_paint_order_text(node, g_tag, here.in_clip)
                continue
            elif local in _SETTLE_SHAPES:
                diagonal = math.sqrt((here.wide * here.wide + here.tall * here.tall) / 2.0)
                for p in ("x", "cx", "x1", "x2"):
                    _settle_remake(node, p, lambda s, w=here.wide, f=here.font, rf=here.root_font, rvw=here.root_vw, rvh=here.root_vh: _flatten_svg_length_px(s, w, f, rf, rvw, rvh))
                for p in ("width", "rx"):
                    _settle_remake(node, p, lambda s, w=here.wide, f=here.font, rf=here.root_font, rvw=here.root_vw, rvh=here.root_vh: _flatten_svg_length_px(s, w, f, rf, rvw, rvh, clamp_non_neg=True))
                for p in ("y", "cy", "y1", "y2"):
                    _settle_remake(node, p, lambda s, h=here.tall, f=here.font, rf=here.root_font, rvw=here.root_vw, rvh=here.root_vh: _flatten_svg_length_px(s, h, f, rf, rvw, rvh))
                for p in ("height", "ry"):
                    _settle_remake(node, p, lambda s, h=here.tall, f=here.font, rf=here.root_font, rvw=here.root_vw, rvh=here.root_vh: _flatten_svg_length_px(s, h, f, rf, rvw, rvh, clamp_non_neg=True))
                _settle_remake(node, "r", lambda s, d=diagonal, f=here.font, rf=here.root_font, rvw=here.root_vw, rvh=here.root_vh: _flatten_svg_length_px(s, d, f, rf, rvw, rvh, clamp_non_neg=True))
                if local in ("rect", "ellipse"):
                    for attr in ("rx", "ry"):
                        raw_r = node.attrib.get(attr)
                        if raw_r is not None:
                            r_num = _parse_svg_number(raw_r)
                            if r_num is not None and r_num < 0.0:
                                node.attrib.pop(attr, None)
                    rx_v = node.attrib.get("rx")
                    ry_v = node.attrib.get("ry")
                    if rx_v is not None and ry_v is None:
                        node.attrib["ry"] = rx_v
                    elif ry_v is not None and rx_v is None:
                        node.attrib["rx"] = ry_v
                if local != "line" and "fill" not in here.named:
                    here.named["fill"] = "rgb(0,0,0)"
                if "stroke" not in here.named:
                    here.named["stroke"] = "none"
                _settle_write_named(node, here.named, _SETTLE_PAINT_PROPS, diagonal, here.font, here.root_font, here.root_vw, here.root_vh)
                _settle_path_length(node, local, here.unit)
                _settle_transform(node, here.wide, here.tall, here.font, here.unit, here.root_font, here.parent_tf, here.root_vw, here.root_vh)
                if here.in_clip:
                    node.attrib["clip-rule"] = "evenodd" if here.clip_rule_evenodd else "nonzero"
                _settle_apply_paint_order_shape(node, local, g_tag, here.in_clip)
                continue

        if local == "clipPath":
            here.in_clip = True
            for ch in node:
                ctag = _strip_ns(ch.tag)
                if ctag in _SETTLE_SHAPES or ctag in ("text", "use") or (ctag == "g" and _USE_OPENED_ATTR in ch.attrib):
                    ch.attrib.pop(_CLIP_SKIP_ATTR, None)
                else:
                    ch.attrib[_CLIP_SKIP_ATTR] = ""

        if "data-jas-live" in node.attrib:
            here.named.clear()

        if needs_bbox:
            stack.append((True, node, False, in_text, _SettleAbove({}, outer_wide, outer_tall, here.font, False, False, here.unit, here.root_font, here.parent_tf, here.root_vw, here.root_vh), is_use_place))

        here.parent_tf = next_parent_tf

        child_in_text = in_text or local == "text"
        for child in reversed(list(node)):
            stack.append((False, child, False, child_in_text, here, False))

    if pending_bbox:
        by_id: dict[str, ET.Element] = {}
        id_stack: list[ET.Element] = [root]
        while id_stack:
            cur = id_stack.pop()
            nid = cur.attrib.get("id")
            if nid is not None and nid not in by_id:
                by_id[nid] = cur
            id_stack.extend(reversed(list(cur)))
        pending_idx = {id(item[0]): idx for idx, item in enumerate(pending_bbox)}
        state = [0] * len(pending_bbox)
        for start in range(len(pending_bbox)):
            if state[start] == 2:
                continue
            rstack: list[tuple[int, bool]] = [(start, False)]
            while rstack:
                idx, ready = rstack.pop()
                if state[idx] == 2:
                    continue
                nd, ab, move_after = pending_bbox[idx]
                if ready:
                    _settle_transform(nd, ab.wide, ab.tall, ab.font, ab.unit, ab.root_font, ab.parent_tf, ab.root_vw, ab.root_vh, by_id)
                    if move_after:
                        _move_to_place(nd, ab.wide, ab.tall, ab.font, ab.root_font, ab.root_vw, ab.root_vh)
                    state[idx] = 2
                    continue
                state[idx] = 1
                rstack.append((idx, True))
                seen: set[int] = {id(nd)}
                scan: list[ET.Element] = []
                if _strip_ns(nd.tag) == "use":
                    tid = _use_href_id(nd)
                    t = by_id.get(tid) if tid is not None else None
                    if t is not None:
                        scan.append(t)
                else:
                    scan.extend(reversed(list(nd)))
                while scan:
                    cur = scan.pop()
                    cid = id(cur)
                    if cid in seen:
                        continue
                    seen.add(cid)
                    ctag = _strip_ns(cur.tag)
                    if (
                        ctag in _FLATTEN_NON_VISUAL_TAGS
                        or ctag == "symbol"
                        or _ascii_lower(_trim_svg_ws(cur.attrib.get("display") or "")) == "none"
                    ):
                        continue
                    dep = pending_idx.get(cid)
                    if dep is not None and state[dep] == 0:
                        rstack.append((dep, False))
                    if ctag == "use":
                        tid = _use_href_id(cur)
                        t = by_id.get(tid) if tid is not None else None
                        if t is not None:
                            scan.append(t)
                    elif ctag not in _SETTLE_SHAPES:
                        scan.extend(reversed(list(cur)))


def _has_active_stroke_attrs(attrs: dict[str, str]) -> bool:
    st = _ascii_lower(_trim_svg_ws(attrs.get("stroke", "none")))
    if st in ("", "none"):
        return False
    sw = attrs.get("stroke-width")
    if sw is not None:
        v = _parse_svg_number_strict(_trim_svg_ws(sw))
        if v is not None and v <= 0.0:
            return False
    return True


def _settle_apply_paint_order_shape(node: ET.Element, local: str, g_tag: str, in_clip: bool) -> None:
    """Lower a stroke-before-fill shape into `<g><shape stroke/><shape fill/></g>` (row 812)."""
    po = node.attrib.pop("paint-order", None)
    if in_clip or po != "stroke" or local == "line":
        return
    fill_v = _ascii_lower(_trim_svg_ws(node.attrib.get("fill", "none")))
    if fill_v in ("", "none") or not _has_active_stroke_attrs(node.attrib):
        return
    orig_tag = node.tag
    each = {k: v for k, v in node.attrib.items() if k not in _SPLIT_GROUPS_OWN}
    stroke_attrs = {k: v for k, v in each.items() if k not in ("fill", "fill-opacity", "fill-rule")}
    stroke_attrs["fill"] = "none"
    fill_attrs = {k: v for k, v in each.items() if k not in _SETTLE_STROKE_PROPS}
    fill_attrs["stroke"] = "none"
    node.tag = g_tag
    node.attrib = {k: v for k, v in node.attrib.items() if k in _SPLIT_GROUPS_OWN}
    node[:] = [ET.Element(orig_tag, stroke_attrs), ET.Element(orig_tag, fill_attrs)]


def _settle_apply_paint_order_text(node: ET.Element, g_tag: str, in_clip: bool) -> None:
    """Lower stroke-before-fill `<text>` (single or multi-line group) into stroke-then-fill (row 812)."""
    is_text = _strip_ns(node.tag) == "text"
    targets = [node] if is_text else [c for c in node if _strip_ns(c.tag) == "text"]
    if not is_text:
        node.attrib.pop("paint-order", None)
    for t_node in targets:
        po = t_node.attrib.pop("paint-order", None)
        desc = list(t_node.iter())[1:]
        for d in desc:
            d.attrib.pop("paint-order", None)
        if in_clip or po != "stroke":
            continue
        has_fill = _ascii_lower(_trim_svg_ws(t_node.attrib.get("fill", "none"))) not in ("", "none") or any(
            _ascii_lower(_trim_svg_ws(d.attrib.get("fill", "none"))) not in ("", "none") for d in desc
        )
        has_stroke = _has_active_stroke_attrs(t_node.attrib) or any(
            _has_active_stroke_attrs(d.attrib) for d in desc
        )
        if not (has_fill and has_stroke):
            continue
        stroke_t = _clone_et_tree(t_node)
        fill_t = _clone_et_tree(t_node)
        for k in list(stroke_t.attrib):
            if k in _SPLIT_GROUPS_OWN:
                del stroke_t.attrib[k]
        for k in list(fill_t.attrib):
            if k in _SPLIT_GROUPS_OWN:
                del fill_t.attrib[k]
        stroke_t.attrib["fill"] = "none"
        for k in ("fill-opacity", "fill-rule"):
            stroke_t.attrib.pop(k, None)
        for d in list(stroke_t.iter())[1:]:
            for k in ("fill", "fill-opacity", "fill-rule"):
                d.attrib.pop(k, None)
        for k in _SETTLE_STROKE_PROPS:
            fill_t.attrib.pop(k, None)
        fill_t.attrib["stroke"] = "none"
        for d in list(fill_t.iter())[1:]:
            for k in _SETTLE_STROKE_PROPS:
                d.attrib.pop(k, None)
        t_node.tag = g_tag
        t_node.attrib = {k: v for k, v in t_node.attrib.items() if k in _SPLIT_GROUPS_OWN}
        t_node.text = ""
        t_node[:] = [stroke_t, fill_t]


def _ellipse_perimeter(rx: float, ry: float) -> float:
    if rx <= 0.0 or ry <= 0.0:
        return 0.0
    if abs(rx - ry) <= 1e-12:
        return 2.0 * math.pi * rx
    n = 64
    dt = (math.pi * 0.5) / n
    total = 0.0
    for i in range(n):
        t = (i + 0.5) * dt
        total += math.hypot(rx * math.sin(t), ry * math.cos(t))
    return 4.0 * total * dt


def _cubic_arc_length(
    p0: tuple[float, float],
    p1: tuple[float, float],
    p2: tuple[float, float],
    p3: tuple[float, float],
) -> float:
    n = 32
    dt = 1.0 / n
    total = 0.0
    for i in range(n):
        t = (i + 0.5) * dt
        mt = 1.0 - t
        dx = 3.0 * mt * mt * (p1[0] - p0[0]) + 6.0 * mt * t * (p2[0] - p1[0]) + 3.0 * t * t * (p3[0] - p2[0])
        dy = 3.0 * mt * mt * (p1[1] - p0[1]) + 6.0 * mt * t * (p2[1] - p1[1]) + 3.0 * t * t * (p3[1] - p2[1])
        total += math.hypot(dx, dy)
    return total * dt


def _shape_path_length_user_units(node: ET.Element, tag: str, unit: float) -> float | None:
    if tag == "line":
        x1 = _parse_svg_number(node.attrib.get("x1")) or 0.0
        y1 = _parse_svg_number(node.attrib.get("y1")) or 0.0
        x2 = _parse_svg_number(node.attrib.get("x2")) or 0.0
        y2 = _parse_svg_number(node.attrib.get("y2")) or 0.0
        return math.hypot(x2 - x1, y2 - y1)
    if tag == "rect":
        w = max(0.0, _parse_svg_number(node.attrib.get("width")) or 0.0)
        h = max(0.0, _parse_svg_number(node.attrib.get("height")) or 0.0)
        if w <= 0.0 or h <= 0.0:
            return 0.0
        rx = min(max(0.0, _parse_svg_number(node.attrib.get("rx")) or 0.0), w * 0.5)
        ry = min(max(0.0, _parse_svg_number(node.attrib.get("ry")) or 0.0), h * 0.5)
        if rx <= 0.0 or ry <= 0.0:
            return 2.0 * (w + h)
        return 2.0 * (w - 2.0 * rx) + 2.0 * (h - 2.0 * ry) + _ellipse_perimeter(rx, ry)
    if tag == "circle":
        r = max(0.0, _parse_svg_number(node.attrib.get("r")) or 0.0)
        return 2.0 * math.pi * r
    if tag == "ellipse":
        rx = max(0.0, _parse_svg_number(node.attrib.get("rx")) or 0.0)
        ry = max(0.0, _parse_svg_number(node.attrib.get("ry")) or 0.0)
        return _ellipse_perimeter(rx, ry)
    if tag in ("polyline", "polygon"):
        nums = _points_numbers(node.attrib.get("points") or "")
        n_pts = len(nums) // 2
        if n_pts < 2:
            return 0.0
        total = 0.0
        for i in range(n_pts - 1):
            total += math.hypot(nums[2 * (i + 1)] - nums[2 * i], nums[2 * (i + 1) + 1] - nums[2 * i + 1])
        if tag == "polygon":
            total += math.hypot(nums[0] - nums[2 * (n_pts - 1)], nums[1] - nums[2 * (n_pts - 1) + 1])
        return total
    if tag == "path":
        d_str = node.attrib.get("d") or ""
        cmds = _parse_path_d(d_str)
        if not cmds:
            return 0.0
        inv = (1.0 / unit) if unit > 0.0 else 1.0
        _, subpaths = _path_fill_and_subpaths(cmds, inv)
        total = 0.0
        for sgs, _, _, _ in subpaths:
            for seg in sgs:
                if seg[0] == "L":
                    total += math.hypot(seg[2][0] - seg[1][0], seg[2][1] - seg[1][1])
                else:
                    total += _cubic_arc_length(seg[1], seg[2], seg[3], seg[4])
        return total
    return None


def _settle_path_length(node: ET.Element, local: str, unit: float) -> None:
    """Scale `stroke-dasharray` and `stroke-dashoffset` by `actual_length / pathLength`.
    A length of nothing, which is also what one that is no number says, makes the first
    dash endless: the line is solid. One below nothing counts as not said."""
    raw_pl = node.attrib.get("pathLength")
    if raw_pl is None:
        return
    raw_da = node.attrib.get("stroke-dasharray")
    if raw_da is None or _ascii_lower(_trim_svg_ws(raw_da)) in ("", "none"):
        return
    s_pl = _trim_svg_ws(raw_pl)
    if s_pl.endswith(","):
        s_pl = _trim_svg_ws(s_pl[:-1])
    pl = _parse_svg_number_strict(s_pl)
    if pl is None or not math.isfinite(pl) or pl == 0.0:
        node.attrib["stroke-dasharray"] = "none"
        return
    if pl < 0.0:
        return
    actual = _shape_path_length_user_units(node, local, unit)
    if actual is None or not math.isfinite(actual) or actual <= 0.0:
        return
    scale = actual / pl
    if not math.isfinite(scale) or scale <= 0.0:
        return
    toks = _split_comma_wsp(raw_da)
    if toks:
        scaled_da: list[str] = []
        ok = True
        for t in toks:
            v = _parse_svg_number_strict(t)
            if v is None:
                ok = False
                break
            scaled_da.append(repr(v * scale))
        if ok and scaled_da:
            node.attrib["stroke-dasharray"] = " ".join(scaled_da)
    raw_do = node.attrib.get("stroke-dashoffset")
    if raw_do is not None:
        v = _parse_svg_number_strict(_trim_svg_ws(raw_do))
        if v is not None:
            node.attrib["stroke-dashoffset"] = repr(v * scale)


# What a browser does not draw waits here, the root's first child, until the uses are opened.
_UNDRAWN_TAG = "jas-undrawn"
_UNDRAWN_ATTR = "data-jas-undrawn"


def _set_aside_undrawn(root: ET.Element) -> None:
    """Take out of the tree what a browser does not draw: elements of another language
    (outside SVG/jas/sodipodi/inkscape) and drawn elements whose conditions are not met.
    The text after one stays. A `<use>` or a text path still finds by its name what is
    inside one, so each is kept in a holder until `_drop_undrawn`; a name belongs to the
    first in the page that has it, drawn or not."""
    allowed_ns = {
        _element_ns_uri(root.tag),
        _SVG_NS,
        _JAS_NS,
        _SODIPODI_NS,
        "http://sodipodi.sourceforge.net/DTD/sodipodi-0.0.dtd",
        _INKSCAPE_NS,
    }
    holder = ET.Element(_UNDRAWN_TAG)
    names: set[str] = set()
    stack: list[tuple[ET.Element, bool]] = [(root, False)]
    while stack:
        node, aside = stack.pop()
        name = node.attrib.get("id")
        if name is not None:
            if aside and name in names:
                del node.attrib["id"]
            names.add(name)
        kept: list[ET.Element] = []
        inside: list[tuple[ET.Element, bool]] = []
        for ch in node:
            if _strip_ns(ch.tag) == "namedview":
                kept.append(ch)
                continue
            foreign = _element_ns_uri(ch.tag) not in allowed_ns
            if not foreign and _conditions_met(ch):
                kept.append(ch)
                inside.append((ch, aside))
                continue
            if ch.tail:
                if kept:
                    kept[-1].tail = (kept[-1].tail or "") + ch.tail
                else:
                    node.text = (node.text or "") + ch.tail
                ch.tail = None
            if foreign:
                # Nothing it says is SVG but its name.
                named = ch.attrib.get("id")
                ch.tag = _UNDRAWN_TAG
                ch.attrib.clear()
                if named is not None:
                    ch.attrib["id"] = named
            ch.attrib[_UNDRAWN_ATTR] = ""
            holder.append(ch)
            inside.append((ch, True))
        if len(kept) != len(node):
            node[:] = kept
        stack.extend(reversed(inside))
    if len(holder) > 0:
        root.insert(0, holder)


def _drop_undrawn(root: ET.Element) -> None:
    if any(c.tag == _UNDRAWN_TAG for c in root):
        root[:] = [c for c in root if c.tag != _UNDRAWN_TAG]


def _settle_containers(root: ET.Element) -> None:
    """Settle kept `<a>`, `<switch>`, `<use>` placements/wrappers, and nested `<svg>`
    elements to `<g>`, normalize lengths/units, and hand down inherited paint, stroke,
    and visibility attributes (Rows 626/627/639/641; mirrors Rust `foreign::settle`
    and Swift `settleForeignSvg`)."""
    rf = _settle_plain_size(root, 16.0, 16.0, *_root_viewport_size(root.attrib, 16.0))
    root_font = rf if rf is not None else 16.0
    root_vw, root_vh = _root_viewport_size(root.attrib, root_font)
    vb = _flatten_view_box(root.attrib)
    if vb is not None:
        root_w, root_h = vb[2], vb[3]
    else:
        rw = _flatten_svg_length_px(root.attrib.get("width"), 300.0, root_font, root_font, root_vw, root_vh)
        rh = _flatten_svg_length_px(root.attrib.get("height"), 150.0, root_font, root_font, root_vw, root_vh)
        root_w = rw if rw is not None else 300.0
        root_h = rh if rh is not None else 150.0
    _settle_gradient_hrefs(root)
    _settle_node(root, root_w, root_h, root_font, False, {}, True, 0, False, root_font, None, root_vw, root_vh)


def _has_deep_group(root: ET.Element) -> bool:
    stack: list[tuple[ET.Element, int, bool]] = [(root, 0, False)]
    while stack:
        node, depth, in_text = stack.pop()
        local = _strip_ns(node.tag)
        if depth > _MAX_GROUP_DEPTH and _flatten_is_deep_container(local, depth, in_text):
            return True
        child_in_text = in_text or local == "text"
        for child in node:
            stack.append((child, depth + 1, child_in_text))
    return False


def _flatten_carried(
    attr: str,
    raw: str,
    font: float,
    root_font: float,
    root_vw: float = 300.0,
    root_vh: float = 150.0,
) -> str:
    """What a container of deep groups hands down when it is opened: a length that
    goes by the size of its letters, `font`, is a number, for the child may have
    letters of another size. Where `font` is not known (NaN) the words stay.
    Viewport-% tokens in stroke-dasharray stay as `%` while sibling length tokens
    (e.g. `1em 20%`) still settle against `font`.
    Mirrors Rust `foreign::carried` and Swift `carriedLength`."""
    if attr == "stroke-dasharray":
        toks = _split_comma_wsp(raw) or []
        if not toks or all(_parse_svg_number_strict(t) is not None or t.endswith("%") for t in toks):
            return raw
        out: list[str] = []
        for t in toks:
            if t.endswith("%"):
                v = _parse_svg_number_strict(t[:-1])
                if v is None or v < 0.0:
                    return raw
                out.append(t)
            elif _is_css_calc(t) and "%" in t:
                out.append(t)
            else:
                v = _flatten_svg_length_px(t, math.nan, font, root_font, root_vw, root_vh, clamp_non_neg=True)
                if v is None:
                    return raw
                out.append(_fmt_full(v))
        return " ".join(out)
    if attr == "font-size":
        got: list[float | None] = [font if math.isfinite(font) else None]
    elif attr in ("stroke-width", "stroke-dashoffset", "letter-spacing"):
        if _is_css_calc(raw) and "%" in raw:
            return raw
        got = [_flatten_svg_length_px(raw, math.nan, font, root_font, root_vw, root_vh, clamp_non_neg=(attr == "stroke-width"))]
    else:
        return raw
    if not got or None in got or all(_parse_svg_number_strict(t) is not None for t in _split_comma_wsp(raw) or []):
        return raw
    return " ".join(_fmt_full(v) for v in got)


def _flatten_deep_groups(root: ET.Element) -> dict[str, bool]:
    """Flatten container elements (``<g>``, ``<a>``, ``<switch>``, nested
    ``<svg>``) nested deeper than 64 levels (rows 615, 617, 618). Mirrors Rust
    ``flatten_deep_groups`` and Swift ``flattenDeepGroups``.
    """
    outcome = {
        "flattened": False,
        "dropped_clip": False,
        "dropped_mask": False,
        "dropped_filter": False,
    }
    if not _has_deep_group(root):
        return outcome

    root_font = _settle_font_size(root.attrib.get("font-size", ""), 16.0, 16.0, *_root_viewport_size(root.attrib, 16.0))
    if root_font is None:
        root_font = 16.0
    root_vw, root_vh = _root_viewport_size(root.attrib, root_font)
    vb = _flatten_view_box(root.attrib)
    if vb is not None:
        root_w, root_h = vb[2], vb[3]
    else:
        rw = _flatten_svg_length_px(root.attrib.get("width"), 300.0, root_font, root_font, root_vw, root_vh)
        rh = _flatten_svg_length_px(root.attrib.get("height"), 150.0, root_font, root_font, root_vw, root_vh)
        root_w = rw if rw is not None else 300.0
        root_h = rh if rh is not None else 150.0

    elems: list[ET.Element] = []
    parents: list[int | None] = []
    locals_list: list[str] = []
    children_idx: list[list[int]] = []
    depths: list[int] = []
    is_container_list: list[bool] = []
    is_tier1_list: list[bool] = []
    has_protected_list: list[bool] = []
    svg_vp_tf_list: list[str | None] = []
    svg_clips_list: list[bool] = []
    use_targets: set[str] = set()
    fonts: list[float] = []

    # The last: the size of the letters round the node, NaN where only a `use` tells.
    extract_stack: list[tuple[int | None, ET.Element, int, bool, float, float, float]] = [
        (None, root, 0, False, root_w, root_h, root_font)
    ]
    while extract_stack:
        parent_idx, node, depth, in_text, vp_w, vp_h, font = extract_stack.pop()
        idx = len(elems)
        if parent_idx is not None:
            children_idx[parent_idx].append(idx)
        local = _strip_ns(node.tag)
        is_container = _flatten_is_deep_container(local, depth, in_text)
        style_map = _flatten_parse_style_map(node.attrib["style"]) if "style" in node.attrib else None

        if depth > 0:
            if local in ("defs", "symbol"):
                font = math.nan
            own_font = _settle_font_size(node.attrib.get("font-size", ""), font, root_font, root_vw, root_vh)
            if own_font is not None:
                font = own_font
        if local == "svg" and depth > 0:
            vp_tf, child_w, child_h, _ = _flatten_inner_svg_viewport(
                node.attrib, vp_w, vp_h, font if math.isfinite(font) else root_font, root_font, root_vw, root_vh)
            svg_clips = _flatten_nested_svg_clips(node.attrib, style_map)
        else:
            vp_tf, child_w, child_h, svg_clips = None, vp_w, vp_h, False

        is_tier1 = is_container and _flatten_is_tier1_attrs(local, node.attrib)
        svg_needs_use_font = local == "svg" and depth > 0 and not math.isfinite(font)
        has_protected = is_container and (
            _flatten_non_none_prop(node.attrib, style_map, "clip-path") is not None
            or _flatten_non_none_prop(node.attrib, style_map, "mask") is not None
            or _flatten_non_none_prop(node.attrib, style_map, "filter") is not None
            or _ascii_lower(_trim_svg_ws(_flatten_attr_or_style(node.attrib, style_map, "isolation") or "")) == "isolate"
            or bool(_trim_svg_ws(node.attrib.get("class") or ""))
            or svg_clips
            or svg_needs_use_font
        )
        if local == "use":
            if "href" in node.attrib:
                href = node.attrib["href"]
            elif f"{{{_XLINK_NS}}}href" in node.attrib:
                href = node.attrib[f"{{{_XLINK_NS}}}href"]
            else:
                href = node.attrib.get("xlink:href", "")
            tid = _link_fragment_id(href)
            if tid is not None:
                use_targets.add(tid)

        kids = list(node)
        if local == "switch":
            chosen = _flatten_first_drawn(kids)
            kids = [chosen] if chosen is not None else []
        child_in_text = in_text or local == "text"

        elems.append(node)
        parents.append(parent_idx)
        locals_list.append(local)
        children_idx.append([])
        depths.append(depth)
        is_container_list.append(is_container)
        is_tier1_list.append(is_tier1)
        has_protected_list.append(has_protected)
        svg_vp_tf_list.append(vp_tf)
        svg_clips_list.append(svg_clips)
        fonts.append(font)
        for child in reversed(kids):
            extract_stack.append((idx, child, depth + 1, child_in_text, child_w, child_h, font))

    n = len(elems)
    open_flag = [False] * n

    # Pass 1 (Tier 1, bottom-up): open lossless containers anywhere in a deep branch first.
    subtree_max = [0] * n
    for i in range(n - 1, -1, -1):
        max_child = 0
        for c in children_idx[i]:
            if subtree_max[c] > max_child:
                max_child = subtree_max[c]
        m = max(max_child, depths[i]) if is_container_list[i] else max_child
        if is_tier1_list[i] and m > _MAX_GROUP_DEPTH:
            open_flag[i] = True
            subtree_max[i] = max(0, max_child - 1)
        else:
            subtree_max[i] = m

    # Pass 2 (Tier 2, bottom-up): open unprotected containers anywhere in a deep branch.
    kept_depth = [0] * n
    for i in range(n):
        child_depth = kept_depth[i] if open_flag[i] else kept_depth[i] + 1
        for c in children_idx[i]:
            kept_depth[c] = child_depth
    subtree_max2 = [0] * n
    for i in range(n - 1, -1, -1):
        max_child = 0
        for c in children_idx[i]:
            if subtree_max2[c] > max_child:
                max_child = subtree_max2[c]
        if open_flag[i]:
            subtree_max2[i] = max_child
        else:
            m = max(max_child, kept_depth[i]) if is_container_list[i] else max_child
            if is_container_list[i] and not has_protected_list[i] and m > _MAX_GROUP_DEPTH:
                open_flag[i] = True
                subtree_max2[i] = max(0, max_child - 1)
            else:
                subtree_max2[i] = m

    # Pass 3 (Tier 3, top-down): open remaining containers from depth 65 downward.
    kept_depth = [0] * n
    for i in range(n):
        if not open_flag[i] and is_container_list[i] and kept_depth[i] > _MAX_GROUP_DEPTH:
            open_flag[i] = True
        child_depth = kept_depth[i] if open_flag[i] else kept_depth[i] + 1
        for c in children_idx[i]:
            kept_depth[c] = child_depth

    any_opened = any(open_flag)

    class _Carry:
        __slots__ = ("transforms", "inherited", "opacity", "display_none_depth", "clip_path")

        def __init__(self) -> None:
            self.transforms: list[str] = []
            self.inherited: dict[str, list[str]] = {}
            self.opacity: float = 1.0
            self.display_none_depth: int = 0
            self.clip_path: str | None = None

        def is_empty(self) -> bool:
            return (
                not self.transforms
                and self.opacity >= 1.0
                and self.display_none_depth == 0
                and self.clip_path is None
                and all(not v for v in self.inherited.values())
            )

        def push_opened(self, idx: int, out_flags: dict[str, bool]):
            attrib = elems[idx].attrib
            style_map = _flatten_parse_style_map(attrib["style"]) if "style" in attrib else None

            tf_count = 0
            t = _trim_svg_ws(attrib.get("transform") or "")
            if t:
                self.transforms.append(t)
                tf_count += 1
            vp_tf = svg_vp_tf_list[idx]
            if vp_tf is not None:
                self.transforms.append(vp_tf)
                tf_count += 1

            pushed_attrs: list[str] = []
            for attr in _FLATTEN_INHERITED_ATTRS:
                v = _flatten_attr_or_style(attrib, style_map, attr)
                if v is not None:
                    vs = _trim_svg_ws(v)
                    if vs and _ascii_lower(vs) != "inherit":
                        self.inherited.setdefault(attr, []).append(
                            _flatten_carried(attr, vs, fonts[idx], root_font, root_vw, root_vh))
                        pushed_attrs.append(attr)

            prev_opacity = self.opacity
            op_s = _flatten_attr_or_style(attrib, style_map, "opacity")
            if op_s is not None:
                op = _flatten_parse_opacity(op_s)
                if op is not None:
                    # Multiplying opacity when opening a group is exact for a single child
                    # and not for siblings that lie over one another; the Row 552 notice covers it.
                    self.opacity *= op

            had_display_none = False
            disp = _flatten_attr_or_style(attrib, style_map, "display")
            if disp is not None and _ascii_lower(_trim_svg_ws(disp)) == "none":
                self.display_none_depth += 1
                had_display_none = True

            if svg_clips_list[idx]:
                out_flags["dropped_clip"] = True
            if _flatten_non_none_prop(attrib, style_map, "mask") is not None:
                out_flags["dropped_mask"] = True
            if _flatten_non_none_prop(attrib, style_map, "filter") is not None:
                out_flags["dropped_filter"] = True

            prev_clip = self.clip_path
            my_clip = _flatten_non_none_prop(attrib, style_map, "clip-path")
            visual_kids = [c for c in children_idx[idx] if locals_list[c] not in _FLATTEN_NON_VISUAL_TAGS]
            has_own_tf = tf_count > 0

            if prev_clip is not None:
                if has_own_tf or len(visual_kids) != 1:
                    out_flags["dropped_clip"] = True
                    self.clip_path = None
                elif my_clip is not None and my_clip != prev_clip:
                    out_flags["dropped_clip"] = True
                    self.clip_path = None

            if my_clip is not None:
                if len(visual_kids) == 1:
                    lone_idx = visual_kids[0]
                    lone_has_tf = bool(_trim_svg_ws(elems[lone_idx].attrib.get("transform") or "")) or svg_vp_tf_list[lone_idx] is not None
                    if lone_has_tf:
                        out_flags["dropped_clip"] = True
                    elif self.clip_path is None:
                        self.clip_path = my_clip
                elif visual_kids:
                    out_flags["dropped_clip"] = True

            return (tf_count, pushed_attrs, prev_opacity, had_display_none, prev_clip)

        def pop_opened(self, undo) -> None:
            tf_count, pushed_attrs, prev_opacity, had_display_none, prev_clip = undo
            for _ in range(tf_count):
                self.transforms.pop()
            for attr in pushed_attrs:
                self.inherited[attr].pop()
            self.opacity = prev_opacity
            if had_display_none and self.display_none_depth > 0:
                self.display_none_depth -= 1
            self.clip_path = prev_clip

        def apply_to(self, attrib: dict[str, str], font: float, out_flags: dict[str, bool]) -> None:
            if self.is_empty():
                return
            own_size = attrib.get("font-size")
            if own_size is not None and self.inherited.get("font-size"):
                attrib["font-size"] = _flatten_carried("font-size", own_size, font, root_font, root_vw, root_vh)
            had_own_tf = bool(_trim_svg_ws(attrib.get("transform") or ""))
            if self.transforms:
                combined = " ".join(self.transforms)
                own = _trim_svg_ws(attrib.get("transform") or "")
                if own:
                    combined = f"{combined} {own}"
                attrib["transform"] = combined
            for attr, stack in self.inherited.items():
                if stack:
                    cur = attrib.get(attr)
                    if cur is None or not _trim_svg_ws(cur) or _ascii_lower(_trim_svg_ws(cur)) == "inherit":
                        attrib[attr] = stack[-1]
                        if "style" in attrib:
                            sm = _flatten_parse_style_map(attrib["style"])
                            if attr in sm and _ascii_lower(_trim_svg_ws(sm[attr])) == "inherit":
                                cleaned = _flatten_strip_style_prop(attrib["style"], attr)
                                if cleaned:
                                    attrib["style"] = cleaned
                                else:
                                    attrib.pop("style", None)
            if self.display_none_depth > 0:
                attrib["display"] = "none"
            if self.opacity < 1.0:
                own_op = 1.0
                from_style = False
                if "style" in attrib:
                    sm = _flatten_parse_style_map(attrib["style"])
                    if "opacity" in sm:
                        v = _flatten_parse_opacity(sm["opacity"])
                        if v is not None:
                            own_op = v
                            from_style = True
                if not from_style:
                    op_s = attrib.get("opacity")
                    if op_s is not None:
                        v = _flatten_parse_opacity(op_s)
                        if v is not None:
                            own_op = v
                else:
                    cleaned = _flatten_strip_style_prop(attrib["style"], "opacity")
                    if cleaned:
                        attrib["style"] = cleaned
                    else:
                        attrib.pop("style", None)
                # Multiplying opacity when opening a group is exact for a single child
                # and not for siblings that lie over one another; the Row 552 notice covers it.
                combined_op = max(0.0, min(1.0, self.opacity * own_op))
                attrib["opacity"] = repr(combined_op)
            if self.clip_path is not None:
                style_map = _flatten_parse_style_map(attrib["style"]) if "style" in attrib else None
                existing = _flatten_non_none_prop(attrib, style_map, "clip-path")
                if had_own_tf:
                    out_flags["dropped_clip"] = True
                elif existing is not None:
                    if existing != self.clip_path:
                        out_flags["dropped_clip"] = True
                else:
                    attrib["clip-path"] = self.clip_path

    g_tag = f"{{{_SVG_NS}}}g" if root.tag.startswith(f"{{{_SVG_NS}}}") else "g"

    def build_subtree(
        start_idx: int,
        clone: bool,
        strip_descendant_ids: bool,
        budget: list[int],
        out_flags: dict[str, bool],
    ) -> ET.Element | None:
        carry = _Carry()
        out_stack: list[ET.Element] = []
        out_children: list[list[ET.Element]] = []
        work: list[tuple[str, object]] = [("enter", start_idx)]

        while work:
            kind, payload = work.pop()
            if kind == "enter":
                idx = payload  # type: ignore[assignment]
                is_root = idx == start_idx
                if not is_root and open_flag[idx]:
                    undo = carry.push_opened(idx, out_flags)
                    work.append(("exit_open", undo))
                    for c in reversed(children_idx[idx]):
                        work.append(("enter", c))
                else:
                    if budget[0] <= 0:
                        return None
                    budget[0] -= 1
                    orig = elems[idx]
                    force_g = is_root and start_idx > 0 and open_flag[idx]
                    if clone:
                        node = ET.Element(g_tag if force_g else orig.tag, dict(orig.attrib))
                        node.text = orig.text
                        node.tail = orig.tail
                    else:
                        node = orig
                        if force_g:
                            node.tag = g_tag
                    if force_g and svg_vp_tf_list[idx] is not None:
                        outer = _trim_svg_ws(node.attrib.get("transform") or "")
                        vp_tf = svg_vp_tf_list[idx]
                        node.attrib["transform"] = f"{outer} {vp_tf}" if outer else vp_tf
                    if not is_root:
                        if strip_descendant_ids:
                            node.attrib.pop("id", None)
                        if locals_list[idx] not in _FLATTEN_NON_VISUAL_TAGS:
                            carry.apply_to(node.attrib, fonts[idx], out_flags)
                    prev_carry = carry
                    carry = _Carry()
                    out_stack.append(node)
                    out_children.append([])
                    work.append(("exit_kept", prev_carry))
                    for c in reversed(children_idx[idx]):
                        work.append(("enter", c))
            elif kind == "exit_open":
                carry.pop_opened(payload)
            else:
                carry = payload  # type: ignore[assignment]
                finished = out_stack.pop()
                finished[:] = out_children.pop()
                if out_children:
                    out_children[-1].append(finished)
                else:
                    return finished
        return None

    # Stash opened containers — and kept nodes whose immediate parent is opened
    # (so step 6 will apply ancestor carry onto the live copy) — whenever their
    # id is referenced by any <use>, BEFORE mutating live nodes (Row 724).
    stashed_defs: list[ET.Element] = []
    clone_budget = [_FLATTEN_USE_CLONE_LIMIT]
    dummy_flags = {"flattened": False, "dropped_clip": False, "dropped_mask": False, "dropped_filter": False}
    if use_targets:
        for i in range(1, n):
            p = parents[i]
            if open_flag[i] or (p is not None and open_flag[p]):
                nid = elems[i].attrib.get("id")
                if nid and nid in use_targets:
                    cloned = build_subtree(i, clone=True, strip_descendant_ids=True, budget=clone_budget, out_flags=dummy_flags)
                    if cloned is not None:
                        stashed_defs.append(cloned)

    # Rebuild the live tree in place.
    outcome["flattened"] = any_opened
    build_subtree(0, clone=False, strip_descendant_ids=False, budget=[n + 1], out_flags=outcome)

    if stashed_defs:
        # Place stashed <use> targets at index 0 so `open_uses` resolves them
        # before any mutated live element carrying the same id.
        if len(root) > 0 and _strip_ns(root[0].tag) == "defs":
            root[0].extend(stashed_defs)
        else:
            defs_tag = f"{{{_SVG_NS}}}defs" if root.tag.startswith(f"{{{_SVG_NS}}}") else "defs"
            defs_node = ET.Element(defs_tag)
            defs_node.extend(stashed_defs)
            root.insert(0, defs_node)

    return outcome


_XML_WS_CHARS = frozenset((" ", "\t", "\n", "\r"))


def _is_xml_name_start(cp: int) -> bool:
    return (
        cp == 0x3A or cp == 0x5F
        or (0x41 <= cp <= 0x5A) or (0x61 <= cp <= 0x7A)
        or (0xC0 <= cp <= 0xD6) or (0xD8 <= cp <= 0xF6)
        or (0xF8 <= cp <= 0x2FF) or (0x370 <= cp <= 0x37D)
        or (0x37F <= cp <= 0x1FFF) or (0x200C <= cp <= 0x200D)
        or (0x2070 <= cp <= 0x218F) or (0x2C00 <= cp <= 0x2FEF)
        or (0x3001 <= cp <= 0xD7FF) or (0xF900 <= cp <= 0xFDCF)
        or (0xFDF0 <= cp <= 0xFFFD) or (0x10000 <= cp <= 0xEFFFF)
    )


def _is_xml_name_char(cp: int) -> bool:
    return (
        _is_xml_name_start(cp)
        or cp == 0x2D or cp == 0x2E or (0x30 <= cp <= 0x39)
        or cp == 0xB7 or (0x0300 <= cp <= 0x036F) or (0x203F <= cp <= 0x2040)
    )


def _is_xml_ncname(name: str) -> bool:
    if not name or ":" in name:
        return False
    first = ord(name[0])
    if not _is_xml_name_start(first):
        return False
    for ch in name[1:]:
        if not _is_xml_name_char(ord(ch)):
            return False
    return True


def _qname_prefix(name: str) -> str | None:
    colon = name.find(":")
    if colon <= 0 or name.find(":", colon + 1) != -1:
        return None
    prefix = name[:colon]
    local = name[colon + 1:]
    if prefix in ("xml", "xmlns"):
        return None
    if not (_is_xml_ncname(prefix) and _is_xml_ncname(local)):
        return None
    return prefix


def _percent_encode_uri_component(text: str) -> str:
    out: list[str] = []
    for b in text.encode("utf-8"):
        if (0x41 <= b <= 0x5A) or (0x61 <= b <= 0x7A) or (0x30 <= b <= 0x39) or b in (0x2D, 0x2E, 0x5F, 0x7E):
            out.append(chr(b))
        else:
            out.append(f"%{b:02X}")
    return "".join(out)


def _undeclared_prefix_uri(prefix: str) -> str:
    well_known = {
        "xlink": _XLINK_NS,
        "svg": _SVG_NS,
        "jas": _JAS_NS,
        "inkscape": _INKSCAPE_NS,
        "sodipodi": _SODIPODI_NS,
    }
    return well_known.get(prefix) or f"urn:undeclared:{_percent_encode_uri_component(prefix)}"


def _skip_xml_prolog(svg: str) -> int | None:
    n = len(svg)
    i = 1 if svg.startswith("\ufeff") else 0
    while True:
        while i < n and svg[i] in _XML_WS_CHARS:
            i += 1
        if svg.startswith("<!--", i):
            end = svg.find("-->", i + 4)
            if end < 0:
                return None
            i = end + 3
        elif svg.startswith("<?", i):
            end = svg.find("?>", i + 2)
            if end < 0:
                return None
            i = end + 2
        elif svg.startswith("<!DOCTYPE", i):
            j = i + 9
            if j >= n or svg[j] not in _XML_WS_CHARS:
                return None
            inside = False
            while j < n:
                ch = svg[j]
                if ch in ('"', "'"):
                    close = svg.find(ch, j + 1)
                    if close < 0:
                        return None
                    j = close + 1
                elif ch == "[":
                    inside = True
                    j += 1
                elif ch == "]":
                    inside = False
                    j += 1
                elif ch == ">" and not inside:
                    j += 1
                    break
                elif ch == "<" and svg.startswith("<!--", j):
                    end = svg.find("-->", j + 4)
                    if end < 0:
                        return None
                    j = end + 3
                else:
                    j += 1
            else:
                return None
            i = j
        else:
            return i


def _mend_svg_namespaces(svg: str, added: list[str] | None = None) -> str:
    """Declare any XML namespace prefixes used without an in-scope ``xmlns:<p>``
    declaration on the root element so Expat opens drawings copied without
    ``xmlns:xlink`` (row 860), matching Rust and Swift. Malformed markup is
    returned untouched so the XML parser refuses it."""
    if ":" not in svg:
        return svg
    start = _skip_xml_prolog(svg)
    if start is None or start >= len(svg) or svg[start] != "<":
        return svg
    n = len(svg)
    i = start
    root_insert_pos: int | None = None
    scope_stack: list[set[str]] = []
    # How many open elements declare each prefix.
    in_scope: dict[str, int] = {}
    missing: list[str] = []
    missing_set: set[str] = set()

    def _close() -> None:
        for prefix in scope_stack.pop():
            in_scope[prefix] -= 1

    while i < n:
        lt = svg.find("<", i)
        if lt < 0:
            break
        i = lt
        if svg.startswith("<!--", i):
            end = svg.find("-->", i + 4)
            if end < 0:
                return svg
            i = end + 3
            continue
        if svg.startswith("<![CDATA[", i):
            end = svg.find("]]>", i + 9)
            if end < 0:
                return svg
            i = end + 3
            continue
        if svg.startswith("<?", i):
            end = svg.find("?>", i + 2)
            if end < 0:
                return svg
            i = end + 2
            continue
        if svg.startswith("</", i):
            end = svg.find(">", i + 2)
            if end < 0:
                return svg
            if scope_stack:
                _close()
            i = end + 1
            continue
        if svg.startswith("<!", i):
            return svg

        # Start tag
        j = i + 1
        tag_start = j
        while j < n and svg[j] not in _XML_WS_CHARS and svg[j] not in ("/", ">"):
            j += 1
        tag_name = svg[tag_start:j]
        if not tag_name:
            return svg

        elem_declared: set[str] = set()
        elem_used: list[str] = []
        tag_pfx = _qname_prefix(tag_name)
        if tag_pfx is not None:
            elem_used.append(tag_pfx)

        is_root = root_insert_pos is None
        self_closing = False
        while True:
            ws_start = j
            while j < n and svg[j] in _XML_WS_CHARS:
                j += 1
            if j >= n:
                return svg
            if svg[j] == ">":
                if is_root:
                    root_insert_pos = j
                j += 1
                break
            if svg.startswith("/>", j):
                if is_root:
                    root_insert_pos = j
                self_closing = True
                j += 2
                break
            if j == ws_start:
                # Missing required whitespace before attribute.
                return svg
            attr_start = j
            while j < n and svg[j] not in _XML_WS_CHARS and svg[j] not in ("=", "/", ">"):
                j += 1
            attr_name = svg[attr_start:j]
            if not attr_name:
                return svg
            while j < n and svg[j] in _XML_WS_CHARS:
                j += 1
            if j >= n or svg[j] != "=":
                return svg
            j += 1
            while j < n and svg[j] in _XML_WS_CHARS:
                j += 1
            if j >= n or svg[j] not in ('"', "'"):
                return svg
            quote = svg[j]
            j += 1
            val_end = svg.find(quote, j)
            if val_end < 0:
                return svg
            if "<" in svg[j:val_end]:
                return svg
            j = val_end + 1

            if attr_name.startswith("xmlns:"):
                decl_pfx = attr_name[6:]
                if decl_pfx not in ("xml", "xmlns") and _is_xml_ncname(decl_pfx):
                    elem_declared.add(decl_pfx)
            elif attr_name != "xmlns":
                apfx = _qname_prefix(attr_name)
                if apfx is not None:
                    elem_used.append(apfx)

        scope_stack.append(elem_declared)
        for pfx in elem_declared:
            in_scope[pfx] = in_scope.get(pfx, 0) + 1
        for pfx in elem_used:
            if not in_scope.get(pfx) and pfx not in missing_set:
                missing_set.add(pfx)
                missing.append(pfx)
        if self_closing:
            _close()
        i = j

    if not missing or root_insert_pos is None:
        return svg
    if added is not None:
        added.extend(missing)
    decl_str = "".join(f' xmlns:{p}="{_undeclared_prefix_uri(p)}"' for p in missing)
    return svg[:root_insert_pos] + decl_str + svg[root_insert_pos:]


def _expat_fromstring_skipping_ext_entities(src: str) -> ET.Element:
    """Parse XML with Expat's ``SkippedEntityHandler`` installed so undeclared
    general entity references in documents with an external DTD subset (or
    internal-subset parameter entity reference) and not ``standalone="yes"``
    are skipped in element content as well as attributes (XML 1.0 §4.1,
    matching Chrome and Expat; row 893)."""
    import xml.parsers.expat as expat

    tb = ET.TreeBuilder()
    p = expat.ParserCreate("utf-8", "\x01")
    p.buffer_text = True

    def _fix(name: str) -> str:
        if "\x01" in name:
            uri, local = name.split("\x01", 1)
            return f"{{{uri}}}{local}"
        return name

    def _start(tag: str, attrs: dict[str, str]) -> None:
        tb.start(_fix(tag), {_fix(k): v for k, v in attrs.items()})

    p.StartElementHandler = _start
    p.EndElementHandler = lambda tag: tb.end(_fix(tag))
    p.CharacterDataHandler = tb.data
    p.SkippedEntityHandler = lambda _name, _is_pe: None
    try:
        p.Parse(src.encode("utf-8"), True)
    except expat.ExpatError as exc:
        raise ET.ParseError(str(exc)) from exc
    return tb.close()


def _et_fromstring(src: str) -> ET.Element:
    try:
        return ET.fromstring(src)
    except ET.ParseError as exc:
        if "undefined entity" not in str(exc):
            raise
        return _expat_fromstring_skipping_ext_entities(src)


def _svg_for_parser(svg: str, added: list[str] | None = None) -> str:
    """Clean raw SVG text before ElementTree parses it: strip characters XML
    1.0 cannot hold, and only mend undeclared namespace prefixes when Expat
    refuses the raw text (row 860, so sound files and DOCTYPE ATTLIST
    declarations are never scanned or overwritten)."""
    cleaned = _NOT_XML.sub("", svg)
    try:
        _et_fromstring(cleaned)
        return cleaned
    except ET.ParseError:
        return _mend_svg_namespaces(cleaned, added)


def _parse_svg_root(svg: str) -> tuple[ET.Element, str, set[str]] | None:
    """Parse cleaned SVG text once; only run `_mend_svg_namespaces` if Expat
    refuses the raw text. Returns `(root, parsed_svg, added_prefixes)`."""
    cleaned = _NOT_XML.sub("", svg)
    try:
        return _et_fromstring(cleaned), cleaned, set()
    except ET.ParseError:
        added: list[str] = []
        mended = _mend_svg_namespaces(cleaned, added)
        if not added:
            return None
        try:
            return _et_fromstring(mended), mended, set(added)
        except ET.ParseError:
            return None


def try_svg_to_document(svg: str) -> Document | None:
    """Parse an SVG string and return a Document, or ``None`` if the XML is ill-formed.

    Mirrors Rust ``try_svg_to_document`` and Swift ``trySvgToDocument``.
    """
    parsed = _parse_svg_root(svg)
    if parsed is None:
        return None
    root, src, added = parsed
    return _svg_root_to_document(root, svg, mended_svg=src, added_prefixes=added)


def open_svg_or_refuse(svg: str, filename: str) -> tuple[Document | None, dict | None]:
    """What File > Open does with a file's text: ``(document, None)``, or, for
    text that is not well-formed XML, ``(None, params)`` for
    ``workspace/dialogs/open_refused_notice.yaml``, and no canvas is opened.
    Mirrors Rust and Swift."""
    doc = try_svg_to_document(svg)
    return (doc, None) if doc is not None else (None, {"filename": filename})


def svg_to_document(svg: str) -> Document:
    """Parse an SVG string and return a Document.

    Returns an empty document if the SVG is malformed, logging a warning.
    """
    import logging
    parsed = _parse_svg_root(svg)
    if parsed is None:
        logging.warning("Failed to parse SVG: malformed XML")
        return Document(layers=(Layer(name="Layer", children=()),))
    root, src, added = parsed
    return _svg_root_to_document(root, svg, mended_svg=src, added_prefixes=added)


def _svg_root_to_document(
    root: ET.Element,
    svg: str,
    *,
    mended_svg: str | None = None,
    added_prefixes: set[str] | None = None,
) -> Document:
    old_jas = _is_old_jas_svg(svg, mended_svg=mended_svg, added_prefixes=added_prefixes)
    _strip_css_only_xml_attrs(root, keep_text_transform=old_jas)
    use_css_ctx = _apply_css_only(root, record_use_vars=True)
    _set_aside_undrawn(root)
    _defer_flatten = bool(use_css_ctx and use_css_ctx.get("has_ctx_rules"))
    if not _defer_flatten:
        _flatten_deep_groups(root)
    global _USER_UNIT_SCALE
    global _ACTIVE_STD_GRADIENTS, _ACTIVE_PATTERNS, _DEFAULT_MITER_LIMIT
    global _ACTIVE_CLIP_PATHS, _ACTIVE_SAVED_MASKS, _ACTIVE_BY_ID, _TARGET_AABBS, _VISITING_CLIPS, _VISITING_MASKS
    prev_unit_scale = _USER_UNIT_SCALE
    prev_grads, prev_patterns = _ACTIVE_STD_GRADIENTS, _ACTIVE_PATTERNS
    prev_miter = _DEFAULT_MITER_LIMIT
    prev_clips = _ACTIVE_CLIP_PATHS
    prev_masks = _ACTIVE_SAVED_MASKS
    prev_by_id = _ACTIVE_BY_ID
    prev_target_aabbs = _TARGET_AABBS
    prev_vclips = _VISITING_CLIPS
    prev_vmasks = _VISITING_MASKS
    _USER_UNIT_SCALE = _root_user_unit_pt(root)
    _DEFAULT_MITER_LIMIT = 10.0 if old_jas else 4.0
    try:
        _hoist_legacy_transformed_ids(root)
        _opened_uses = _open_uses(root)
        if use_css_ctx is not None:
            _reapply_css_vars_in_opened_uses(root, use_css_ctx)
        if _opened_uses:
            _box_opened_symbols(root)
        _drop_undrawn(root)
        if _defer_flatten:
            _flatten_deep_groups(root)
        _settle_containers(root)
        if _opened_uses:
            _flatten_deep_groups(root)
        found_grads: dict[str, dict] = {}
        _collect_std_gradients(root, None, found_grads)
        _resolve_std_gradient_hrefs(found_grads)
        _ACTIVE_STD_GRADIENTS = found_grads
        _ACTIVE_PATTERNS = {n.get("id") for n in root.iter() if _strip_ns(n.tag) == "pattern"} - {None}
        _ACTIVE_CLIP_PATHS, _ACTIVE_SAVED_MASKS = _collect_mask_defs(root)
        _TARGET_AABBS = {}
        _ACTIVE_BY_ID = {}
        for n in root.iter():
            nid = n.get("id")
            if nid:
                _ACTIVE_BY_ID.setdefault(nid, n)
        _VISITING_CLIPS = set()
        _VISITING_MASKS = set()
        parsed_setup, parsed_prefs = _parse_jas_print_blocks(root)
        parsed_artboards = _parse_artboards(root)
        layers: list[Layer] = []
        wrapped_at = -1
        # Symbols (master store, SYMBOLS.md §5 / Fork S3): <defs> children parse
        # into doc.symbols (NOT into layers), so masters are never painted in
        # document order. Each <defs> child is its normal element (carrying its
        # id); instances ride the existing <use href="#id"> path in the layers.
        symbols: list[Element] = []
        root_paint = _resolve_node_paint(root, {})
        for child in root:
            # Skip namedview — its children are pulled out above.
            if _strip_ns(child.tag) == "namedview":
                continue
            # A <defs> block holds the master store: its element children become
            # doc.symbols, never layers.
            if _strip_ns(child.tag) == "defs":
                for def_child in child:
                    # A master is named by its id. What another program keeps in
                    # `<defs>` without one nothing can draw.
                    master = _parse_element(def_child, root_paint)
                    if master is not None and master.id is not None:
                        symbols.append(master)
                continue
            elem = _parse_element(child, root_paint)
            if elem is None:
                continue
            if isinstance(elem, Layer):
                layers.append(elem)
            elif isinstance(elem, Group) and _strip_ns(child.tag) == "g":
                # Promote top-level <g> groups to layers (name, id & mask carried over).
                layers.append(Layer(children=elem.children, name=elem.name or "",
                                    opacity=elem.opacity, transform=elem.transform,
                                    blend_mode=elem.blend_mode, visibility=elem.visibility,
                                    locked=elem.locked,
                                    isolated_blending=elem.isolated_blending,
                                    knockout_group=elem.knockout_group,
                                    mask=elem.mask, id=elem.id))
            else:
                # Wrap standalone elements (including a synthetic Group from
                # clip-path + mask) in a default layer.
                if wrapped_at != len(layers):
                    layers.append(Layer(children=(elem,), name=""))
                    wrapped_at = len(layers)
                else:
                    layers[-1] = dataclasses.replace(
                        layers[-1], children=layers[-1].children + (elem,))
        # The root's own opacity is over the drawing as one picture: on its one
        # layer, or on a layer round them all.
        root_opacity = max(0.0, min(1.0, _parse_opacity(root)))
        if root_opacity < 1.0 and len(layers) == 1:
            layers = [dataclasses.replace(layers[0], opacity=layers[0].opacity * root_opacity)]
        elif root_opacity < 1.0 and layers:
            layers = [Layer(children=tuple(layers), name="", opacity=root_opacity)]
        if not layers:
            layers = [Layer(name="Layer", children=())]
        return dedupe_element_ids(normalize_document(Document(
            layers=tuple(layers),
            symbols=tuple(symbols),
            artboards=parsed_artboards,
            artboard_options=_parse_artboard_options(root),
            document_setup=parsed_setup,
            print_preferences=parsed_prefs)))
    finally:
        _USER_UNIT_SCALE = prev_unit_scale
        _ACTIVE_STD_GRADIENTS, _ACTIVE_PATTERNS = prev_grads, prev_patterns
        _DEFAULT_MITER_LIMIT = prev_miter
        _ACTIVE_CLIP_PATHS = prev_clips
        _ACTIVE_SAVED_MASKS = prev_masks
        _ACTIVE_BY_ID = prev_by_id
        _TARGET_AABBS = prev_target_aabbs
        _VISITING_CLIPS = prev_vclips
        _VISITING_MASKS = prev_vmasks


_UNREAD_ORDER = (
    "image",
    "clip_path",
    "mask",
    "filter",
    "pattern",
    "marker",
    "foreign_object",
    "animation",
    "deep_groups",
    "external_stylesheet",
    "word_spacing",
    "text_places",
    "text_length",
    "vertical_text",
    "letter_order",
    "blending",
    "paint_order",
    "text_line_style",
    "long_dash_list",
    "motion_path",
    "text_features",
    "css_box",
)
_UNREAD_BROWSER_CSS_ONLY_PROPS: frozenset[str] = frozenset({
    "-webkit-mask", "-webkit-mask-image",
    "offset-path", "offset",
    "outline", "outline-style", "outline-width", "outline-color",
    "animation", "animation-name",
    "background", "background-color", "background-image",
    "border", "border-top", "border-right", "border-bottom", "border-left",
    "border-style", "border-top-style", "border-right-style", "border-bottom-style", "border-left-style",
    "border-width", "border-top-width", "border-right-width", "border-bottom-width", "border-left-width",
    "padding", "padding-top", "padding-right", "padding-bottom", "padding-left",
    "box-shadow",
    "text-shadow", "font-width", "font-kerning",
    "font-feature-settings", "font-variation-settings",
    "font-variant-ligatures", "font-variant-numeric", "font-variant-east-asian",
    "font-variant-position", "font-variant-alternates", "font-variant-emoji",
    "font-synthesis", "font-synthesis-weight", "font-synthesis-style",
    "font-synthesis-small-caps", "font-synthesis-position",
    "-webkit-text-security", "-webkit-writing-mode",
})
_UNREAD_LINE_STYLES: frozenset[str] = frozenset({
    "solid", "dashed", "dotted", "double", "groove", "ridge", "inset", "outset",
})
_UNREAD_OUTLINE_STYLES: frozenset[str] = _UNREAD_LINE_STYLES | frozenset({"auto"})
_UNREAD_STRETCH_NON_NORMAL: frozenset[str] = frozenset({
    "ultra-condensed", "extra-condensed", "condensed", "semi-condensed",
    "semi-expanded", "expanded", "extra-expanded", "ultra-expanded",
})
_UNREAD_FVC_UNSUPPORTED: frozenset[str] = frozenset({
    "all-small-caps", "petite-caps", "all-petite-caps", "unicase", "titling-caps",
})
_UNREAD_FV_LONGHAND_ATTRS: tuple[str, ...] = (
    "_u_font-variant-caps",
    "_u_font-variant-ligatures",
    "_u_font-variant-numeric",
    "_u_font-variant-east-asian",
    "_u_font-variant-position",
    "_u_font-variant-alternates",
    "_u_font-variant-emoji",
)
_UNREAD_FV_LONGHAND_INDEX: dict[str, int] = {
    "font-variant-ligatures": 1,
    "font-variant-numeric": 2,
    "font-variant-east-asian": 3,
    "font-variant-position": 4,
    "font-variant-alternates": 5,
    "font-variant-emoji": 6,
}
_UNREAD_FV_LONGHAND_ATTR_INDEX: dict[str, int] = {
    lp: idx for idx, lp in enumerate(_UNREAD_FV_LONGHAND_ATTRS)
}
_UNREAD_FONT_EXTRA_ATTRS: tuple[str, ...] = (
    "font-size-adjust",
    "font-stretch",
    "_u_font-kerning",
    "_u_font-feature-settings",
    "_u_font-variation-settings",
)
_UNREAD_FS_LONGHAND_ATTRS: tuple[str, ...] = (
    "_u_font-synthesis-weight",
    "_u_font-synthesis-style",
    "_u_font-synthesis-small-caps",
    "_u_font-synthesis-position",
)
_UNREAD_FV_ALL_BITS: int = sum(1 << (8 + i) for i in range(7))


def _unread_parse_font_synthesis(raw: str) -> tuple[str, str, str, str] | None:
    """Validate and expand CSS Fonts 4 `font-synthesis` into its 4 longhands."""
    low = _ascii_lower(_trim_svg_ws(raw))
    if not low:
        return None
    if low == "none":
        return ("none", "none", "none", "none")
    toks = _split_svg_ws(low)
    if not toks or len(toks) > 4:
        return None
    seen: set[str] = set()
    for t in toks:
        if t not in ("weight", "style", "small-caps", "position") or t in seen:
            return None
        seen.add(t)
    # Keep `font-synthesis: weight style` harmless (CSS Fonts 3 default).
    return (
        "auto" if "weight" in seen else "none",
        "auto" if "style" in seen else "none",
        "auto",
        "auto",
    )


def _unread_box_4_sides(toks: list[str]) -> tuple[str, str, str, str]:
    n = len(toks)
    if n == 1:
        return (toks[0], toks[0], toks[0], toks[0])
    if n == 2:
        return (toks[0], toks[1], toks[0], toks[1])
    if n == 3:
        return (toks[0], toks[1], toks[2], toks[1])
    return (toks[0], toks[1], toks[2], toks[3])


_UNREAD_EXPANDED_SHORTHANDS: frozenset[str] = frozenset({
    "outline", "padding", "border",
    "border-top", "border-right", "border-bottom", "border-left",
    "border-style", "border-width", "background", "offset",
})
_UNREAD_INTERMEDIATE_SHORTHAND_ATTRS: frozenset[str] = frozenset({
    "_u_border-top", "_u_border-right", "_u_border-bottom", "_u_border-left",
    "_u_border-style", "_u_border-width",
})
_UNREAD_BG_IMAGE_FUNCS: tuple[str, ...] = (
    "url(", "linear-gradient(", "radial-gradient(", "conic-gradient(",
    "repeating-linear-gradient(", "repeating-radial-gradient(", "repeating-conic-gradient(",
    "-webkit-linear-gradient(", "-webkit-radial-gradient(",
    "-webkit-repeating-linear-gradient(", "-webkit-repeating-radial-gradient(",
    "-webkit-gradient(", "-webkit-cross-fade(",
    "image-set(", "-webkit-image-set(", "cross-fade(", "image(", "element(",
)
# CSS Color 4 §6.2 deprecated CSS2 system color keywords (accepted by browsers).
_UNREAD_DEPRECATED_SYSTEM_COLORS: frozenset[str] = frozenset({
    "activeborder", "activecaption", "appworkspace", "background",
    "buttonhighlight", "buttonshadow", "captiontext",
    "inactiveborder", "inactivecaption", "inactivecaptiontext",
    "infobackground", "infotext", "menu", "menutext", "scrollbar",
    "threeddarkshadow", "threedface", "threedhighlight", "threedlightshadow", "threedshadow",
    "window", "windowframe", "windowtext",
})
_UNREAD_BG_KWS: frozenset[str] = frozenset({
    "repeat", "repeat-x", "repeat-y", "no-repeat", "space", "round",
    "scroll", "fixed", "local", "border-box", "padding-box", "content-box", "border-area", "text",
})
_UNREAD_BG_POS_KWS: frozenset[str] = frozenset({"left", "right", "top", "bottom", "center"})
_UNREAD_BG_SIZE_KWS: frozenset[str] = frozenset({"auto", "cover", "contain"})
_UNREAD_OFFSET_KWS: frozenset[str] = frozenset({
    "none", "auto", "reverse", "normal", "/", "left", "right", "top", "bottom", "center",
})


def _unread_unescape_hash_token(s: str) -> str | None:
    """Decode CSS backslash escapes inside a `#...` hash token."""
    out: list[str] = ["#"]
    n = len(s)
    i = 1
    while i < n:
        c = s[i]
        if c == "\\":
            dec = _css_decode_escape(s, i)
            if dec is None:
                return None
            out.append(dec[0])
            i = dec[1]
        elif _is_css_ident_char(c):
            out.append(c)
            i += 1
        else:
            return None
    return "".join(out)


def _unread_unescape_css_token(raw: str) -> str | None:
    """Decode CSS backslash escapes in a single `#hash`, `ident`, or `fn(...)` token."""
    s = _trim_svg_ws(raw)
    if not s:
        return None
    if s[0] == "#":
        if "\\" in s:
            return _unread_unescape_hash_token(s)
        return s
    if "(" not in s:
        if "\\" in s:
            parsed = _css_parse_ident_at(s, 0)
            if parsed is None or parsed[1] != len(s):
                return None
            return parsed[0]
        return s
    lp = s.find("(")
    if lp <= 0 or _find_css_matching_paren(s, lp) != len(s) - 1:
        return None
    fn_raw = s[:lp]
    if "\\" in fn_raw:
        parsed = _css_parse_ident_at(fn_raw, 0)
        if parsed is None or parsed[1] != len(fn_raw):
            return None
        return _ascii_lower(parsed[0]) + s[lp:]
    return s


def _unread_is_css_color(raw: str, depth: int = 0) -> bool:
    """Validate a CSS `<color>` token for the open-unread notice, including CSS escapes,
    CSS Color 4 §6.2 deprecated system colors, and CSS Color 5 `contrast-color(<color>)`."""
    if depth > 8:
        return False
    s = _unread_unescape_css_token(raw)
    if s is None:
        return False
    if s[0] == "#":
        return _parse_color_opt(s, current_color=_BLACK_CSS, allow_transparent=True) is not None
    if "(" not in s:
        if _ascii_lower(s) in _UNREAD_DEPRECATED_SYSTEM_COLORS:
            return True
        return _parse_color_opt(s, current_color=_BLACK_CSS, allow_transparent=True) is not None
    lp = s.find("(")
    if lp <= 0 or not s.endswith(")"):
        return False
    fn_name = _ascii_lower(s[:lp])
    if fn_name == "contrast-color":
        return _unread_is_css_color(s[lp + 1 : -1], depth + 1)
    return _parse_color_opt(s, current_color=_BLACK_CSS, allow_transparent=True) is not None


def _unread_is_bg_image_token(tok: str) -> bool:
    toks = _split_css_top_level_ws(tok)
    if len(toks) != 1:
        return False
    low = _ascii_lower(toks[0])
    return low == "none" or (low.endswith(")") and low.startswith(_UNREAD_BG_IMAGE_FUNCS))


def _unread_parse_background_shorthand(raw: str) -> tuple[str, str] | None:
    """Validate CSS Backgrounds 3 `background` shorthand and return `(bg_color, bg_image)`."""
    layers = _split_css_top_level(raw, ",")
    if not layers:
        return None
    bg_col = "transparent"
    bg_img = "none"
    last_idx = len(layers) - 1
    for li, layer in enumerate(layers):
        toks = _split_css_top_level_ws(layer)
        if not toks:
            return None
        seen_img = seen_col = seen_slash = prev_pos = False
        is_last = li == last_idx
        for t in toks:
            tl = _ascii_lower(t)
            if tl == "/":
                if seen_slash or not prev_pos:
                    return None
                seen_slash = True
                prev_pos = False
            elif _unread_is_bg_image_token(t):
                if seen_img:
                    return None
                seen_img = True
                prev_pos = False
                if tl != "none" and bg_img == "none":
                    bg_img = t
            elif tl in _UNREAD_BG_KWS:
                prev_pos = False
            elif tl in _UNREAD_BG_POS_KWS:
                prev_pos = True
            elif tl in _UNREAD_BG_SIZE_KWS:
                prev_pos = False
            elif _unread_css_len_px(t, allow_pct=True, allow_neg=True) is not None:
                prev_pos = True
            elif is_last and not seen_col and _unread_is_css_color(t):
                seen_col = True
                bg_col = t
                prev_pos = False
            else:
                return None
    return (bg_col, bg_img)


def _unread_is_offset_path_value(raw: str) -> bool:
    """Validate CSS Motion Path 1 `offset-path`."""
    toks = _split_css_top_level_ws(raw)
    if len(toks) == 1:
        tl = _ascii_lower(toks[0])
        return tl == "none" or tl in _CSS_CLIP_BOX_WORDS or (tl.endswith(")") and tl.startswith(_UNREAD_OFFSET_FUNCS))
    if len(toks) == 2:
        a, b = _ascii_lower(toks[0]), _ascii_lower(toks[1])
        a_shape = a.endswith(")") and a.startswith(_UNREAD_OFFSET_FUNCS)
        b_shape = b.endswith(")") and b.startswith(_UNREAD_OFFSET_FUNCS)
        return (a_shape and b in _CSS_CLIP_BOX_WORDS) or (a in _CSS_CLIP_BOX_WORDS and b_shape)
    return False


def _unread_is_css_angle(tok: str) -> bool:
    return _parse_css_angle_deg(_trim_svg_ws(tok)) is not None


def _unread_parse_offset_shorthand(raw: str) -> str | None:
    """Validate CSS Motion Path 1 `offset` shorthand and return the `offset-path` value."""
    low = _ascii_lower(_trim_svg_ws(raw))
    if not low:
        return None
    if low in ("none", "auto"):
        return "none"
    toks = _split_css_top_level_ws(raw)
    if not toks:
        return None
    path_tok: str | None = None
    seen_func = False
    seen_box = False
    for t in toks:
        tl = _ascii_lower(t)
        if tl.endswith(")") and tl.startswith(_UNREAD_OFFSET_FUNCS):
            if seen_func or path_tok == "none":
                return None
            seen_func = True
            path_tok = t
        elif tl in _CSS_CLIP_BOX_WORDS:
            if seen_box or path_tok == "none":
                return None
            seen_box = True
            if path_tok is None:
                path_tok = tl
        elif tl in _UNREAD_OFFSET_KWS:
            if tl == "none":
                if seen_func or seen_box:
                    return None
                if path_tok is None:
                    path_tok = "none"
        elif _unread_css_len_px(t, allow_pct=True, allow_neg=True) is not None or _unread_is_css_angle(t):
            pass
        else:
            return None
    return path_tok if path_tok is not None else "none"


def _unread_is_valid_font_stretch(raw: str) -> bool:
    low = _ascii_lower(_trim_svg_ws(raw))
    if not low:
        return False
    if low == "normal" or low in _UNREAD_STRETCH_NON_NORMAL:
        return True
    v = _parse_css_percentage(low)
    if v is None:
        return False
    return True if _is_css_calc(low) else v >= 0.0


def _unread_is_valid_font_size_adjust(raw: str) -> bool:
    low = _ascii_lower(_trim_svg_ws(raw))
    if not low:
        return False
    if low == "none":
        return True
    toks = _split_css_top_level_ws(low)
    if len(toks) == 2:
        if toks[0] not in ("ex-height", "cap-height", "ch-width", "ic-width", "ic-height"):
            return False
        val_tok = toks[1]
    elif len(toks) == 1:
        val_tok = toks[0]
    else:
        return False
    if val_tok == "from-font":
        return True
    v = _parse_svg_number_strict(val_tok)
    if v is not None:
        return v >= 0.0
    if _is_css_calc(val_tok):
        cv = _eval_css_calc(
            val_tok, mode="number", whole=100.0, font=16.0, root_font=16.0,
            root_vw=300.0, root_vh=150.0, allow_unitless=True, allow_pct=False,
        )
        return cv is not None
    return False


def _unread_is_4char_ascii_string(tok: str) -> bool:
    if len(tok) < 2 or tok[0] not in ('"', "'") or tok[-1] != tok[0]:
        return False
    parsed = _css_parse_string_at(tok, 0)
    if parsed is None or parsed[1] != len(tok):
        return False
    dec = parsed[0]
    if len(dec) != 4:
        return False
    return all(0x20 <= ord(ch) <= 0x7E for ch in dec)


def _unread_is_valid_font_feature_settings(raw: str) -> bool:
    low = _ascii_lower(_trim_svg_ws(raw))
    if low == "normal":
        return True
    items = _split_css_top_level(raw, ",")
    if not items:
        return False
    for item in items:
        toks = _split_css_top_level_ws(item)
        if not (1 <= len(toks) <= 2):
            return False
        if not _unread_is_4char_ascii_string(toks[0]):
            return False
        if len(toks) == 2:
            v = _ascii_lower(toks[1])
            if v not in ("on", "off"):
                if _is_css_calc(v):
                    if _parse_css_number(v) is None:
                        return False
                else:
                    digits = v[1:] if v[:1] in ("+", "-") else v
                    if not digits or not all("0" <= c <= "9" for c in digits):
                        return False
    return True


def _unread_is_valid_font_variation_settings(raw: str) -> bool:
    low = _ascii_lower(_trim_svg_ws(raw))
    if low == "normal":
        return True
    items = _split_css_top_level(raw, ",")
    if not items:
        return False
    for item in items:
        toks = _split_css_top_level_ws(item)
        if len(toks) != 2:
            return False
        if not _unread_is_4char_ascii_string(toks[0]):
            return False
        if _parse_css_number(toks[1]) is None:
            return False
    return True


def _css_unread_sh_part(sh_prop: str, dest_prop: str, sub: str | None) -> str | None:
    """Resolve one longhand `dest_prop` from a `var()`-substituted unread shorthand `sh_prop`."""
    if sub is None:
        return None
    t = _trim_svg_ws(sub)
    if not t:
        return None
    low = _ascii_lower(t)
    if low in _CSS_WIDE_KEYWORDS or low == "revert-layer":
        return low
    if not _unread_is_valid_css_box_prop(sh_prop, t):
        return None
    if sh_prop == "outline":
        parsed = _unread_parse_line_shorthand(t, is_outline=True)
        if parsed is None:
            return None
        if dest_prop == "_u_outline-style":
            return parsed[0]
        if dest_prop == "_u_outline-width":
            return parsed[1]
        if dest_prop == "_u_outline-color":
            return parsed[2]
        return None
    if sh_prop in ("border", "border-top", "border-right", "border-bottom", "border-left"):
        parsed = _unread_parse_line_shorthand(t, is_outline=False)
        if parsed is None:
            return None
        return parsed[0] if dest_prop.endswith("-style") else parsed[1]
    if sh_prop in ("border-style", "border-width", "padding"):
        toks = _split_css_top_level_ws(low if sh_prop == "border-style" else t)
        sides = _unread_box_4_sides(toks)
        if "-top" in dest_prop:
            return sides[0]
        if "-right" in dest_prop:
            return sides[1]
        if "-bottom" in dest_prop:
            return sides[2]
        if "-left" in dest_prop:
            return sides[3]
        return None
    if sh_prop == "background":
        parsed_bg = _unread_parse_background_shorthand(t)
        if parsed_bg is None:
            return None
        return parsed_bg[0] if dest_prop == "_u_background-color" else parsed_bg[1]
    if sh_prop == "offset":
        return _unread_parse_offset_shorthand(t)
    return None


def _unread_shorthand_covered(prop: str) -> tuple[str, ...]:
    if prop == "outline":
        return ("_u_outline-style", "_u_outline-width", "_u_outline-color")
    if prop == "background":
        return ("_u_background-color", "_u_background-image")
    if prop == "offset":
        return ("_u_offset-path",)
    if prop == "animation":
        return ("_u_animation-name",)
    if prop == "padding":
        return ("_u_padding-top", "_u_padding-right", "_u_padding-bottom", "_u_padding-left")
    if prop == "border":
        return (
            "_u_border-top", "_u_border-right", "_u_border-bottom", "_u_border-left",
            "_u_border-style", "_u_border-width",
            "_u_border-top-style", "_u_border-right-style", "_u_border-bottom-style", "_u_border-left-style",
            "_u_border-top-width", "_u_border-right-width", "_u_border-bottom-width", "_u_border-left-width",
        )
    if prop in ("border-top", "border-right", "border-bottom", "border-left"):
        return (f"_u_{prop}-style", f"_u_{prop}-width")
    if prop == "border-style":
        return ("_u_border-top-style", "_u_border-right-style", "_u_border-bottom-style", "_u_border-left-style")
    if prop == "border-width":
        return ("_u_border-top-width", "_u_border-right-width", "_u_border-bottom-width", "_u_border-left-width")
    return ()


def _unread_is_css_custom_ident(s: str) -> bool:
    t = _trim_svg_ws(s)
    if not t:
        return False
    low = _ascii_lower(t)
    if low in ("initial", "inherit", "unset", "revert", "revert-layer", "default"):
        return False
    if "0" <= t[0] <= "9":
        return False
    if t[0] == "-" and (len(t) < 2 or t[1] == "-" or ("0" <= t[1] <= "9")):
        return False
    for ch in t:
        o = ord(ch)
        if not (o >= 0x80 or ("a" <= ch <= "z") or ("A" <= ch <= "Z") or ("0" <= ch <= "9") or ch in ("-", "_")):
            return False
    return True


def _unread_fv_alt_fn_slot(tok: str) -> int | None:
    if not tok.endswith(")") or "(" not in tok:
        return None
    open_i = tok.index("(")
    name = tok[:open_i]
    args = tok[open_i + 1:-1]
    if "(" in args or ")" in args:
        return None
    fn_info = {
        "stylistic": (1, False),
        "styleset": (2, True),
        "character-variant": (3, True),
        "swash": (4, False),
        "ornaments": (5, False),
        "annotation": (6, False),
    }.get(name)
    if fn_info is None:
        return None
    slot, multi = fn_info
    if multi:
        parts = args.split(",")
        return slot if parts and all(_unread_is_css_custom_ident(p) for p in parts) else None
    return slot if _unread_is_css_custom_ident(args) else None


def _unread_fv_token_info(tok: str) -> tuple[int, int, bool] | None:
    """Return `(longhand_idx, sub_slot, fires)` for a CSS Fonts 4 `font-variant`
    token, or `None` if not a valid non-singleton token."""
    if tok == "small-caps":
        return (0, 0, False)
    if tok in _UNREAD_FVC_UNSUPPORTED:
        return (0, 0, True)
    if tok == "common-ligatures":
        return (1, 0, False)
    if tok == "no-common-ligatures":
        return (1, 0, True)
    if tok in ("discretionary-ligatures", "no-discretionary-ligatures"):
        return (1, 1, True)
    if tok in ("historical-ligatures", "no-historical-ligatures"):
        return (1, 2, True)
    if tok in ("contextual", "no-contextual"):
        return (1, 3, True)
    if tok in ("lining-nums", "oldstyle-nums"):
        return (2, 0, True)
    if tok in ("proportional-nums", "tabular-nums"):
        return (2, 1, True)
    if tok in ("diagonal-fractions", "stacked-fractions"):
        return (2, 2, True)
    if tok == "ordinal":
        return (2, 3, True)
    if tok == "slashed-zero":
        return (2, 4, True)
    if tok in ("jis78", "jis83", "jis90", "jis04", "simplified", "traditional"):
        return (3, 0, True)
    if tok in ("full-width", "proportional-width"):
        return (3, 1, True)
    if tok == "ruby":
        return (3, 2, True)
    if tok in ("sub", "super"):
        return (4, 0, True)
    if tok == "historical-forms":
        return (5, 0, True)
    alt_slot = _unread_fv_alt_fn_slot(tok)
    if alt_slot is not None:
        return (5, alt_slot, True)
    if tok in ("text", "emoji", "unicode"):
        return (6, 0, True)
    return None


def _unread_eval_fv_longhand(lh_idx: int, raw: str) -> bool | None:
    """Validate one `font-variant-*` longhand value (`lh_idx` in `0..6`):
    return `None` if invalid, `False` if valid and harmless, `True` if it fires."""
    low = _ascii_lower(_trim_svg_ws(raw))
    if not low:
        return None
    if low == "normal":
        return False
    if lh_idx == 1 and low == "none":
        return True
    toks = _split_css_ws_tokens(low)
    if not toks:
        return None
    seen = 0
    any_fires = False
    for tok in toks:
        info = _unread_fv_token_info(tok)
        if info is None or info[0] != lh_idx:
            return None
        bit = 1 << info[1]
        if seen & bit:
            return None
        seen |= bit
        if info[2]:
            any_fires = True
    return any_fires


def _unread_parse_fv_shorthand(raw: str) -> tuple[str, ...] | None:
    """Validate a CSS Fonts 4 `font-variant` shorthand value and expand it into
    its 7 normalized longhand values `(caps, lig, num, ea, pos, alt, emoji)`,
    or return `None` if invalid."""
    low = _ascii_lower(_trim_svg_ws(raw))
    if not low:
        return None
    if low == "normal":
        return ("normal",) * 7
    if low == "none":
        return ("normal", "none", "normal", "normal", "normal", "normal", "normal")
    toks = _split_css_ws_tokens(low)
    if not toks:
        return None
    seen = [0] * 7
    parts: list[list[str]] = [[] for _ in range(7)]
    for tok in toks:
        info = _unread_fv_token_info(tok)
        if info is None:
            return None
        lh, slot, _ = info
        bit = 1 << slot
        if seen[lh] & bit:
            return None
        seen[lh] |= bit
        parts[lh].append(tok)
    return tuple(" ".join(p) if p else "normal" for p in parts)
_UNREAD_OFFSET_FUNCS: tuple[str, ...] = (
    "path(", "ray(", "circle(", "ellipse(", "inset(", "polygon(", "rect(", "xywh(", "shape(", "url(",
)
_UNREAD_ANIM_KWS: frozenset[str] = frozenset({
    "none", "normal", "reverse", "alternate", "alternate-reverse",
    "forwards", "backwards", "both", "running", "paused", "infinite",
    "linear", "ease", "ease-in", "ease-out", "ease-in-out", "step-start", "step-end",
    "initial", "inherit", "unset", "revert", "revert-layer",
})
# Single declarative table for inherited text-feature CSS properties (Item 289b):
# (attr_name, bit_index, harmless_words, mode)
_UNREAD_TEXT_FEAT_TABLE: tuple[tuple[str, int, tuple[str, ...], str], ...] = (
    ("_u_text-shadow", 0, ("none",), "non_harmless"),
    ("font-size-adjust", 1, ("none",), "non_harmless"),
    ("font-stretch", 2, ("normal",), "stretch"),
    ("_u_font-width", 3, ("normal",), "stretch"),
    ("_u_font-kerning", 4, ("auto", "normal"), "only_none"),
    ("_u_font-feature-settings", 5, ("normal",), "non_harmless"),
    ("_u_font-variation-settings", 6, ("normal",), "non_harmless"),
    ("_u_font-variant-attr", 7, (), "fv_shorthand"),
    ("_u_font-variant-caps", 8, (), "fv_0"),
    ("_u_font-variant-ligatures", 9, (), "fv_1"),
    ("_u_font-variant-numeric", 10, (), "fv_2"),
    ("_u_font-variant-east-asian", 11, (), "fv_3"),
    ("_u_font-variant-position", 12, (), "fv_4"),
    ("_u_font-variant-alternates", 13, (), "fv_5"),
    ("_u_font-variant-emoji", 14, (), "fv_6"),
    ("_u_font-synthesis", 15, (), "font_synth"),
    ("_u_font-synthesis-weight", 16, ("auto",), "only_none"),
    ("_u_font-synthesis-style", 17, ("auto",), "only_none"),
    ("_u_font-synthesis-small-caps", 18, ("auto",), "only_none"),
    ("_u_font-synthesis-position", 19, ("auto",), "only_none"),
    ("_u_-webkit-text-security", 20, ("none",), "webkit_sec"),
)


def _unread_css_len_px(tok: str, allow_pct: bool = True, allow_neg: bool = False) -> float | None:
    """Parse a CSS `<length>` (or `<length-percentage>` when `allow_pct`) for CSS box
    properties. Non-zero lengths require a CSS unit, including inside `calc()`."""
    low = _ascii_lower(_trim_svg_ws(tok))
    if not low:
        return None
    if _is_css_calc(low):
        v = _eval_css_calc(
            low, mode="length", whole=100.0, font=16.0, root_font=16.0,
            root_vw=300.0, root_vh=150.0, allow_unitless=False, allow_pct=allow_pct,
        )
        if v is None:
            return None
        return v if allow_neg else max(0.0, v)
    parsed = _split_css_number_and_unit(low)
    if parsed is None:
        return None
    val, unit = parsed
    if not allow_neg and val < 0.0:
        return None
    if unit == "":
        return 0.0 if val == 0.0 else None
    if unit == "%":
        return val if allow_pct else None
    if "\\" in unit:
        u_parsed = _css_parse_ident_at(unit, 0)
        if u_parsed is None or u_parsed[1] != len(unit):
            return None
        unit = _ascii_lower(u_parsed[0])
    if unit in _CSS_LENGTH_UNITS:
        return val
    return None


def _unread_is_line_width(tok: str) -> bool:
    low = _ascii_lower(_trim_svg_ws(tok))
    if low in ("thin", "medium", "thick"):
        return True
    return _unread_css_len_px(tok, allow_pct=False, allow_neg=False) is not None


def _unread_parse_line_shorthand(raw: str, is_outline: bool) -> tuple[str, str, str] | None:
    """Validate and split `border*` or `outline` into `(style, width, color)`."""
    toks = _split_css_top_level_ws(raw)
    if not (1 <= len(toks) <= 3):
        return None
    st = "none"
    w = "medium"
    c = "currentcolor"
    seen_w = seen_s = seen_c = False
    for t in toks:
        tl = _ascii_lower(t)
        is_st = (tl == "none" or tl in _UNREAD_OUTLINE_STYLES) if is_outline else (tl in ("none", "hidden") or tl in _UNREAD_LINE_STYLES)
        if not seen_s and is_st:
            seen_s = True
            st = tl
        elif not seen_w and _unread_is_line_width(t):
            seen_w = True
            w = tl
        elif not seen_c and ((is_outline and tl == "invert") or _unread_is_css_color(t)):
            seen_c = True
            c = t
        else:
            return None
    return (st, w, c)


def _unread_is_valid_css_box_prop(prop: str, raw: str) -> bool:
    """Validate open-unread CSS properties (`padding*`, `border*`, `outline*`,
    `background*`, `offset*`, `box-shadow`, `text-shadow`, `font-kerning`,
    `font-width`, `font-feature-settings`, `font-variation-settings`)
    so invalid declarations are dropped as in CSS."""
    low = _ascii_lower(_trim_svg_ws(raw))
    if not low:
        return False
    if low in _CSS_WIDE_KEYWORDS or low == "revert-layer":
        return True
    if prop in ("padding", "padding-top", "padding-right", "padding-bottom", "padding-left"):
        toks = _split_css_top_level_ws(raw)
        max_n = 4 if prop == "padding" else 1
        return 1 <= len(toks) <= max_n and all(
            _unread_css_len_px(t, allow_pct=True, allow_neg=False) is not None for t in toks
        )
    if prop in ("border-width", "border-top-width", "border-right-width", "border-bottom-width", "border-left-width", "outline-width"):
        toks = _split_css_top_level_ws(raw)
        max_n = 4 if prop == "border-width" else 1
        return 1 <= len(toks) <= max_n and all(_unread_is_line_width(t) for t in toks)
    if prop in ("border-style", "border-top-style", "border-right-style", "border-bottom-style", "border-left-style"):
        toks = _split_css_top_level_ws(low)
        max_n = 4 if prop == "border-style" else 1
        return 1 <= len(toks) <= max_n and all(t in ("none", "hidden") or t in _UNREAD_LINE_STYLES for t in toks)
    if prop == "outline-style":
        return low == "none" or low in _UNREAD_OUTLINE_STYLES
    if prop == "outline-color":
        return low == "invert" or _unread_is_css_color(raw)
    if prop == "background-color":
        return _unread_is_css_color(raw)
    if prop == "background-image":
        layers = _split_css_top_level(raw, ",")
        return bool(layers) and all(_unread_is_bg_image_token(layer) for layer in layers)
    if prop == "background":
        return _unread_parse_background_shorthand(raw) is not None
    if prop == "offset-path":
        return _unread_is_offset_path_value(raw)
    if prop == "offset":
        return _unread_parse_offset_shorthand(raw) is not None
    if prop == "font-kerning":
        return low in ("auto", "normal", "none")
    if prop == "font-width":
        return _unread_is_valid_font_stretch(raw)
    if prop == "font-feature-settings":
        return _unread_is_valid_font_feature_settings(raw)
    if prop == "font-variation-settings":
        return _unread_is_valid_font_variation_settings(raw)
    if prop in ("border", "border-top", "border-right", "border-bottom", "border-left", "outline"):
        return _unread_parse_line_shorthand(raw, is_outline=(prop == "outline")) is not None
    if prop in ("box-shadow", "text-shadow"):
        is_box = prop == "box-shadow"
        max_lens = 4 if is_box else 3
        if _ascii_lower(_css_unescape_ident_preserve_case(raw)) == "none":
            return True
        layers = _split_css_top_level(raw, ",")
        if not layers:
            return False
        for layer in layers:
            toks = _split_css_top_level_ws(layer)
            if not toks:
                return False
            seen_inset = seen_color = in_lens = done_lens = False
            len_count = 0
            for t in toks:
                tl = _ascii_lower(_css_unescape_ident_preserve_case(t))
                if is_box and tl == "inset":
                    if seen_inset:
                        return False
                    seen_inset = True
                    if in_lens:
                        done_lens = True
                        in_lens = False
                elif _unread_css_len_px(t, allow_pct=False, allow_neg=(len_count != 2)) is not None:
                    if done_lens or len_count >= max_lens:
                        return False
                    in_lens = True
                    len_count += 1
                elif not seen_color and _unread_is_css_color(t):
                    seen_color = True
                    if in_lens:
                        done_lens = True
                        in_lens = False
                else:
                    return False
            if not (2 <= len_count <= max_lens):
                return False
        return True
    return True


def _unread_len_is_zero(tok: str) -> bool:
    v = _unread_css_len_px(tok, allow_pct=False, allow_neg=False)
    return v is not None and v == 0.0


def _unread_len_is_pos(tok: str) -> bool:
    v = _unread_css_len_px(tok, allow_pct=True, allow_neg=False)
    return v is not None and v > 0.0


def _unread_update_text_feat_mask(node: ET.Element, mask: int) -> int:
    """Update the inherited text-feature bitmask from `_UNREAD_TEXT_FEAT_TABLE`."""
    parent_mask = mask
    for attr_name, bit, harmless, mode in _UNREAD_TEXT_FEAT_TABLE:
        raw = node.attrib.get(attr_name)
        if raw is None:
            continue
        low = _ascii_lower(_trim_svg_ws(raw))
        if not low:
            continue
        bits = _UNREAD_FV_ALL_BITS if mode == "fv_shorthand" else (1 << bit)
        if low in ("inherit", "unset", "revert", "revert-layer"):
            mask = (mask & ~bits) | (parent_mask & bits)
            continue
        if low == "initial":
            mask &= ~bits
            continue
        if mode == "fv_shorthand":
            parts = _unread_parse_fv_shorthand(low)
            if parts is None:
                continue
            for lh_i, part in enumerate(parts):
                if _unread_eval_fv_longhand(lh_i, part):
                    mask |= (1 << (8 + lh_i))
                else:
                    mask &= ~(1 << (8 + lh_i))
            continue
        if mode.startswith("fv_"):
            res = _unread_eval_fv_longhand(int(mode[3:]), low)
            if res is None:
                continue
            fires = res
        elif mode == "non_harmless":
            fires = _ascii_lower(_css_unescape_ident_preserve_case(raw)) not in harmless
        elif mode == "only_none":
            fires = low == "none"
        elif mode == "webkit_sec":
            fires = low in ("disc", "circle", "square")
        elif mode == "stretch":
            if low in harmless:
                fires = False
            elif low in _UNREAD_STRETCH_NON_NORMAL:
                fires = True
            else:
                v = _parse_css_percentage(low)
                if v is not None:
                    if _is_css_calc(low):
                        v = max(0.0, v)
                    fires = v >= 0.0 and abs(v - 100.0) > 1e-6
                else:
                    fires = False
        elif mode == "font_synth":
            toks = set(_split_svg_ws(low))
            if not toks:
                fires = False
            elif "none" in toks:
                fires = True
            elif toks <= {"weight", "style", "small-caps", "position"}:
                fires = not ({"weight", "style"} <= toks)
            else:
                fires = False
        else:
            fires = False
        if fires:
            mask |= (1 << bit)
        else:
            mask &= ~(1 << bit)
    return mask


def _unread_shape_rend_update(raw: str | None, inherited: bool) -> bool:
    if raw is None:
        return inherited
    low = _ascii_lower(_trim_svg_ws(raw))
    if not low or low == "inherit":
        return inherited
    if low in ("crispedges", "optimizespeed"):
        return True
    if low in ("auto", "geometricprecision", "initial", "unset", "revert", "revert-layer"):
        return False
    return inherited


def _unread_offset_has_path(node: ET.Element) -> bool:
    op = _trim_svg_ws(node.attrib.get("_u_offset-path") or "")
    if op:
        low = _ascii_lower(op)
        if low in ("none", "initial", "inherit", "unset", "revert", "revert-layer"):
            return False
        for tok in _split_css_top_level_ws(low):
            if tok.startswith(_UNREAD_OFFSET_FUNCS) or tok in _CSS_CLIP_BOX_WORDS:
                return True
        return False
    of = _trim_svg_ws(node.attrib.get("_u_offset") or "")
    if of:
        low = _ascii_lower(of)
        if low not in ("none", "auto", "initial", "inherit", "unset", "revert", "revert-layer"):
            for tok in _split_css_top_level_ws(low):
                if tok.startswith(_UNREAD_OFFSET_FUNCS) or tok in _CSS_CLIP_BOX_WORDS:
                    return True
    return False


def _unread_color_is_transparent(raw: str) -> bool:
    s = _unread_unescape_css_token(raw)
    if s is None:
        return False
    low = _ascii_lower(s)
    if low in ("transparent", "none"):
        return True
    c = _parse_color_opt(s, current_color=_BLACK_CSS, allow_transparent=True)
    if c is None:
        return False
    _, _, _, a = c.to_rgba()
    return a <= 1e-6


def _unread_pos_len(raw: str | None) -> bool:
    if raw is None:
        return False
    s = _trim_svg_ws(raw)
    if not s:
        return False
    parsed = _unread_parse_len(s)
    return parsed is None or parsed[0] > 0.0


def _unread_text_has_content(text_node: ET.Element, keep_ws: bool) -> bool:
    """Return True if a ``<text>`` element holds at least one character that
    survives SVG/CSS whitespace collapsing (skipping ``display:none`` and
    non-text tags like ``<title>``)."""
    stack: list[tuple[ET.Element, bool]] = [(text_node, keep_ws)]
    seen = 0
    while stack:
        cur, kws = stack.pop()
        seen += 1
        if seen > 4096:
            return True
        t = _strip_ns(cur.tag)
        if cur is not text_node:
            if t not in ("text", "tspan", "textPath", "a"):
                continue
            if _ascii_lower(_trim_svg_ws(cur.attrib.get("display") or "")) == "none":
                continue
            kws = _unread_keep_ws_update(cur, kws, True)
        if cur.text:
            if kws or any(ch not in (" ", "\t", "\n", "\r") for ch in cur.text):
                return True
        for ch in reversed(list(cur)):
            if ch.tail:
                if kws or any(c not in (" ", "\t", "\n", "\r") for c in ch.tail):
                    return True
            stack.append((ch, kws))
    return False


def _unread_node_has_drawn_box(node: ET.Element, keep_ws: bool = False) -> bool:
    stack: list[tuple[ET.Element, bool]] = [(node, keep_ws)]
    seen = 0
    while stack:
        cur, cur_kws = stack.pop()
        seen += 1
        if seen > 4096:
            return True
        t = _strip_ns(cur.tag)
        if cur is not node:
            if t in _UNREAD_NON_RENDERED_CONTAINERS:
                continue
            if _ascii_lower(_trim_svg_ws(cur.attrib.get("display") or "")) == "none":
                continue
            cur_kws = _unread_keep_ws_update(cur, cur_kws, t in ("text", "tspan", "textPath"))
        if t == "rect":
            if _unread_pos_len(cur.attrib.get("width")) and _unread_pos_len(cur.attrib.get("height")):
                return True
        elif t == "circle":
            if _unread_pos_len(cur.attrib.get("r")):
                return True
        elif t == "ellipse":
            # A radius that is not given takes the other one.
            radii = [r for r in (cur.attrib.get("rx"), cur.attrib.get("ry")) if r is not None]
            if radii and all(_unread_pos_len(r) for r in radii):
                return True
        elif t == "text":
            if _unread_text_has_content(cur, cur_kws):
                return True
        elif t in ("g", "a", "switch"):
            for ch in reversed(list(cur)):
                stack.append((ch, cur_kws))
        else:
            return True
    return False


def _unread_outline_is_visible(node: ET.Element) -> bool:
    os_val = _ascii_lower(_trim_svg_ws(node.attrib.get("_u_outline-style") or ""))
    ow_val = _ascii_lower(_trim_svg_ws(node.attrib.get("_u_outline-width") or ""))
    oc_val = _trim_svg_ws(node.attrib.get("_u_outline-color") or "")
    o_val = _ascii_lower(_trim_svg_ws(node.attrib.get("_u_outline") or ""))
    if ow_val and _unread_len_is_zero(ow_val):
        return False
    if oc_val and _unread_color_is_transparent(oc_val):
        return False
    if os_val:
        return os_val in _UNREAD_OUTLINE_STYLES
    if not o_val or o_val in ("none", "initial", "inherit", "unset", "revert", "revert-layer"):
        return False
    toks = _split_css_top_level_ws(o_val)
    has_style = any(t in _UNREAD_OUTLINE_STYLES for t in toks)
    has_zero = (not ow_val) and any(_unread_len_is_zero(t) for t in toks)
    has_transp = (not oc_val) and any(_unread_color_is_transparent(t) for t in toks)
    return has_style and not has_zero and not has_transp


def _unread_color_is_transparent_or_white(raw: str) -> bool:
    s = _unread_unescape_css_token(raw)
    if s is None:
        return False
    low = _ascii_lower(s)
    if low in ("transparent", "none"):
        return True
    c = _parse_color_opt(s, current_color=_BLACK_CSS, allow_transparent=True)
    if c is None:
        return False
    r, g, b, a = c.to_rgba()
    if a <= 1e-6:
        return True
    return r >= 0.999 and g >= 0.999 and b >= 0.999 and a >= 0.999


def _unread_root_box_is_visible(node: ET.Element) -> bool:
    bg_img = _ascii_lower(_trim_svg_ws(node.attrib.get("_u_background-image") or ""))
    if bg_img and bg_img not in ("none", "initial", "inherit", "unset", "revert", "revert-layer"):
        return True
    bg_col = _trim_svg_ws(node.attrib.get("_u_background-color") or "")
    if bg_col:
        low = _ascii_lower(_unread_unescape_css_token(bg_col) or bg_col)
        if low not in ("transparent", "initial", "inherit", "unset", "revert", "revert-layer"):
            if _unread_is_css_color(bg_col) and not _unread_color_is_transparent_or_white(bg_col):
                return True
    bg = _trim_svg_ws(node.attrib.get("_u_background") or "")
    if bg:
        low = _ascii_lower(bg)
        if low not in ("none", "transparent", "initial", "inherit", "unset", "revert", "revert-layer"):
            if not bg_img and any(fn in low for fn in _UNREAD_BG_IMAGE_FUNCS):
                return True
            if not bg_col:
                for tok in _split_css_top_level_ws(bg):
                    if _unread_is_css_color(tok) and not _unread_color_is_transparent_or_white(tok):
                        return True
    b_sh = _ascii_lower(_trim_svg_ws(node.attrib.get("_u_border") or ""))
    b_sh_parsed = _unread_parse_line_shorthand(b_sh, is_outline=False) if b_sh and b_sh not in ("initial", "inherit", "unset", "revert", "revert-layer") else None
    bs_sh = _ascii_lower(_trim_svg_ws(node.attrib.get("_u_border-style") or ""))
    bs_sh_sides = _unread_box_4_sides(_split_svg_ws(bs_sh)) if bs_sh and bs_sh not in ("initial", "inherit", "unset", "revert", "revert-layer") else None
    bw_sh = _trim_svg_ws(node.attrib.get("_u_border-width") or "")
    bw_sh_toks = _split_css_top_level_ws(bw_sh) if bw_sh and _ascii_lower(bw_sh) not in ("initial", "inherit", "unset", "revert", "revert-layer") else []
    bw_sh_sides = _unread_box_4_sides(bw_sh_toks) if 1 <= len(bw_sh_toks) <= 4 else None
    for idx, side in enumerate(("top", "right", "bottom", "left")):
        side_sh = _ascii_lower(_trim_svg_ws(node.attrib.get(f"_u_border-{side}") or ""))
        side_sh_parsed = _unread_parse_line_shorthand(side_sh, is_outline=False) if side_sh and side_sh not in ("initial", "inherit", "unset", "revert", "revert-layer") else None
        st = _ascii_lower(_trim_svg_ws(node.attrib.get(f"_u_border-{side}-style") or ""))
        if not st:
            if bs_sh_sides is not None:
                st = bs_sh_sides[idx]
            elif side_sh_parsed is not None:
                st = side_sh_parsed[0]
            elif b_sh_parsed is not None:
                st = b_sh_parsed[0]
        if st in _UNREAD_LINE_STYLES:
            w = _ascii_lower(_trim_svg_ws(node.attrib.get(f"_u_border-{side}-width") or ""))
            if not w:
                if bw_sh_sides is not None:
                    w = _ascii_lower(bw_sh_sides[idx])
                elif side_sh_parsed is not None:
                    w = side_sh_parsed[1]
                elif b_sh_parsed is not None:
                    w = b_sh_parsed[1]
            if not (w and _unread_len_is_zero(w)):
                return True
    p_sh = _trim_svg_ws(node.attrib.get("_u_padding") or "")
    p_sh_toks = _split_css_top_level_ws(p_sh) if p_sh and _ascii_lower(p_sh) not in ("0", "initial", "inherit", "unset", "revert", "revert-layer") else []
    p_sh_sides = _unread_box_4_sides(p_sh_toks) if 1 <= len(p_sh_toks) <= 4 else None
    for idx, side in enumerate(("top", "right", "bottom", "left")):
        pv = _trim_svg_ws(node.attrib.get(f"_u_padding-{side}") or "")
        if not pv and p_sh_sides is not None:
            pv = p_sh_sides[idx]
        if pv and _ascii_lower(pv) not in ("0", "initial", "inherit", "unset", "revert", "revert-layer") and _unread_len_is_pos(pv):
            return True
    bsh = _trim_svg_ws(node.attrib.get("_u_box-shadow") or "")
    if bsh:
        bsh_low = _ascii_lower(_unread_unescape_css_token(bsh) or bsh)
        if bsh_low not in ("none", "initial", "inherit", "unset", "revert", "revert-layer"):
            return True
    return False


def _unread_animation_matches_keyframes(node: ET.Element, keyframes: set[str]) -> bool:
    if not keyframes:
        return False
    an = _trim_svg_ws(node.attrib.get("_u_animation-name") or "")
    if an:
        low = _ascii_lower(an)
        if low in ("none", "initial", "inherit", "unset", "revert", "revert-layer"):
            return False
        for part in an.split(","):
            t = _trim_svg_ws(part)
            if len(t) >= 2 and t[0] in ("'", '"') and t[-1] == t[0]:
                t = t[1:-1]
            elif "\\" in t:
                t = _css_unescape_ident_preserve_case(t)
            if t in keyframes:
                return True
        return False
    a = _trim_svg_ws(node.attrib.get("_u_animation") or "")
    if not a:
        return False
    low = _ascii_lower(a)
    if low in ("none", "initial", "inherit", "unset", "revert", "revert-layer"):
        return False
    for layer in _split_css_top_level(a, ","):
        n = len(layer)
        i = 0
        while i < n:
            while i < n and layer[i] in " \t\n\r\f":
                i += 1
            if i >= n:
                break
            ch = layer[i]
            if ch in ("'", '"'):
                q = ch
                i += 1
                start = i
                while i < n and layer[i] != q:
                    if layer[i] == "\\" and i + 1 < n:
                        i += 2
                    else:
                        i += 1
                s_val = layer[start:i]
                if i < n:
                    i += 1
                if s_val in keyframes:
                    return True
                continue
            parsed = _css_parse_ident_at(layer, i)
            if parsed is not None:
                ident, end = parsed
                if end < n and layer[end] == "(":
                    depth = 0
                    i = end
                    while i < n:
                        if layer[i] == "(":
                            depth += 1
                        elif layer[i] == ")":
                            depth -= 1
                            if depth == 0:
                                i += 1
                                break
                        i += 1
                    continue
                i = end
                if _ascii_lower(ident) not in _UNREAD_ANIM_KWS and ident in keyframes:
                    return True
                continue
            depth = 0
            while i < n:
                c = layer[i]
                if c == "(":
                    depth += 1
                elif c == ")" and depth > 0:
                    depth -= 1
                elif depth == 0 and c in " \t\n\r\f":
                    break
                i += 1
    return False
_UNREAD_NON_RENDERED_CONTAINERS = frozenset({
    "defs", "clipPath", "mask", "filter", "pattern", "marker",
    "metadata", "title", "desc", "style", "script", "namedview", "symbol",
})
_UNREAD_ANIMATION_TAGS = frozenset({"animate", "animateTransform", "animateMotion", "set"})
_UNREAD_EMBEDDED_TAGS = frozenset({"foreignObject", "video", "audio"})


def _unread_extract_url_id(val: str) -> str | None:
    low = _trim_svg_ws(val)
    if not low or _ascii_lower(low) == "none":
        return None
    idx = _ascii_lower(low).find("url(")
    if idx < 0:
        return None
    sp = _split_paint_url(low[idx:])
    if sp is not None:
        return _link_fragment_id(sp[1])
    rest = low[idx + 4:]
    end = rest.find(")")
    if end < 0:
        return None
    inner = _trim_svg_ws(_trim_svg_ws(rest[:end]).strip("\"'"))
    return _link_fragment_id(inner)


def _unread_percent_decode(s: str) -> str:
    if "%" not in s:
        return s
    out = bytearray()
    b = s.encode("utf-8")
    i = 0
    n = len(b)
    while i < n:
        if b[i] == 37 and i + 2 < n:
            try:
                out.append(int(b[i + 1:i + 3].decode("ascii"), 16))
                i += 3
                continue
            except ValueError:
                pass
        out.append(b[i])
        i += 1
    try:
        return out.decode("utf-8")
    except UnicodeDecodeError:
        return s


def _unread_url_matches(val: str | None, valid_ids: set[str]) -> bool:
    """Return True if any `url(...)` in `val` is a non-fragment external URL
    or references an id in `valid_ids` (incl. percent-decoded `#id`)."""
    if not val:
        return False
    cur = _trim_svg_ws(val)
    if not cur or _ascii_lower(cur) == "none":
        return False
    while cur:
        idx = _ascii_lower(cur).find("url(")
        if idx < 0:
            return False
        tail = cur[idx:]
        sp = _split_paint_url(tail)
        if sp is not None:
            raw_url = _trim_svg_ws(sp[1])
            cur = sp[2]
        else:
            rest = tail[4:]
            end = rest.find(")")
            if end < 0:
                return True
            raw_url = _trim_svg_ws(_trim_svg_ws(rest[:end]).strip("\"'"))
            cur = rest[end + 1:]
        if not raw_url:
            continue
        if raw_url.startswith("#"):
            frag = raw_url[1:]
            if frag and (frag in valid_ids or _unread_percent_decode(frag) in valid_ids):
                return True
            continue
        uid = _link_fragment_id(raw_url)
        if uid is None:
            return True
        if uid in valid_ids or _unread_percent_decode(uid) in valid_ids:
            return True
    return False


_UNREAD_FILTER_FUNCS = (
    "blur(", "brightness(", "contrast(", "drop-shadow(", "grayscale(",
    "hue-rotate(", "invert(", "opacity(", "saturate(", "sepia(",
)


def _unread_filter_has_func(val: str | None) -> bool:
    """Return True if `val` contains a CSS filter function (e.g. `blur(5px)`, `grayscale(1)`)."""
    if not val:
        return False
    tokens, _ = _mask_layer_tokens(val)
    for t in tokens:
        low = _ascii_lower(t)
        if not low.endswith(")"):
            continue
        if low.startswith("blur("):
            inner = _trim_svg_ws(low[5:-1])
            if not inner:
                continue
            # CSS blur() requires a <length>; bare nonzero number (e.g. blur(5)) is invalid.
            try:
                num = float(inner)
                if num != 0.0:
                    continue
            except ValueError:
                pass
            return True
        for fn in _UNREAD_FILTER_FUNCS[1:]:
            if low.startswith(fn):
                return True
    return False


_UNREAD_WS_UNITS = frozenset({
    "", "%", "px", "pt", "pc", "in", "cm", "mm", "q",
    "em", "ex", "ch", "rem", "vw", "vh", "vmin", "vmax", "lh", "rlh", "ic", "cap",
})


def _unread_word_spacing_state(val: str | None) -> bool | None:
    """Parse a CSS/SVG `word-spacing` value for `svg_unread_parts`:
    True = active non-zero spacing, False = explicit normal/0 reset,
    None = absent/inherited/invalid (keep parent state)."""
    if not val:
        return None
    low = _ascii_lower(_trim_svg_ws(val))
    if not low or low in ("inherit", "unset", "revert"):
        return None
    if low in ("normal", "initial"):
        return False
    if low.startswith(("calc(", "min(", "max(", "clamp(")) and low.endswith(")"):
        return True
    i = 0
    n = len(low)
    if i < n and low[i] in "+-":
        i += 1
    dig = False
    while i < n and low[i].isdigit():
        dig = True
        i += 1
    if i < n and low[i] == ".":
        i += 1
        while i < n and low[i].isdigit():
            dig = True
            i += 1
    if not dig:
        return None
    if i < n and low[i] == "e":
        j = i + 1
        if j < n and low[j] in "+-":
            j += 1
        if j < n and low[j].isdigit():
            i = j
            while i < n and low[i].isdigit():
                i += 1
    unit = low[i:]
    if unit not in _UNREAD_WS_UNITS:
        return None
    try:
        num = float(low[:i])
    except ValueError:
        return None
    if not math.isfinite(num):
        return None
    return num != 0.0


def _unread_text_has_word_sep(node: ET.Element, tag: str) -> bool:
    chunks = [node.text or ""] + [ch.tail or "" for ch in node]
    direct = "".join(chunks)
    if not direct:
        return False
    if "\u00a0" in direct:
        return True
    has_children = len(node) > 0
    s = direct if (has_children or tag != "text") else _trim_svg_ws(direct)
    return any(ch in _SVG_WS for ch in s)


def _unread_parse_css_decls(text: str) -> dict[str, str]:
    decls: dict[str, str] = {}
    for item in _split_css_declarations(text):
        if ":" not in item:
            continue
        k, v = item.split(":", 1)
        k = _ascii_lower(_trim_svg_ws(k))
        v = _trim_svg_ws(v)
        if k and v:
            decls[k] = v
    return decls



_UNREAD_VERTICAL_WMS: frozenset[str] = frozenset({
    "vertical-rl", "vertical-lr", "sideways-rl", "sideways-lr", "tb", "tb-rl",
})
_UNREAD_HORIZ_WMS: frozenset[str] = frozenset({
    "horizontal-tb", "lr", "lr-tb", "rl", "rl-tb", "initial",
})
_UNREAD_LEN_UNITS: frozenset[str] = frozenset({
    "", "px", "pt", "pc", "mm", "cm", "in", "q", "em", "ex", "rem", "ch", "%",
    "vw", "vh", "vmin", "vmax",
})


def _unread_parse_len(raw: str | None) -> tuple[float, str] | None:
    if not raw:
        return None
    s = _trim_svg_ws(raw)
    if not s:
        return None
    i = 0
    n = len(s)
    if i < n and s[i] in "+-":
        i += 1
    dig = False
    while i < n and "0" <= s[i] <= "9":
        dig = True
        i += 1
    if i < n and s[i] == ".":
        i += 1
        while i < n and "0" <= s[i] <= "9":
            dig = True
            i += 1
    if not dig:
        return None
    if i < n and s[i] in "eE":
        j = i + 1
        if j < n and s[j] in "+-":
            j += 1
        k = j
        while k < n and "0" <= s[k] <= "9":
            k += 1
        if k > j:
            i = k
    unit = _ascii_lower(s[i:])
    if unit not in _UNREAD_LEN_UNITS:
        return None
    try:
        v = float(s[:i])
    except ValueError:
        return None
    return (v, unit) if math.isfinite(v) else None


def _unread_parse_len_list(raw: str | None) -> list[tuple[float, str]]:
    if not raw:
        return []
    toks = _split_comma_wsp(raw)
    if not toks:
        return []
    out: list[tuple[float, str]] = []
    for tok in toks:
        p = _unread_parse_len(tok)
        if p is None:
            return []
        out.append(p)
    return out


def _unread_same_len(a: tuple[float, str], b: tuple[float, str]) -> bool:
    u_eq = a[1] == b[1] or (a[1] in ("", "px") and b[1] in ("", "px"))
    return u_eq and abs(a[0] - b[0]) <= 1e-6


def _unread_strip_important(raw: str) -> str:
    s = _trim_svg_ws(raw)
    if len(s) >= 9 and _ascii_lower(s[-9:]) == "important":
        pre = _trim_svg_ws(s[:-9])
        if pre.endswith("!"):
            return _trim_svg_ws(pre[:-1])
    return s


def _unread_opacity_is_zero(raw: str | None) -> bool:
    if raw is None:
        return False
    s = _trim_svg_ws(raw)
    if not s:
        return False
    if s.endswith("%"):
        num = s[:-1]
        if not num or num[-1] in (" ", "\t", "\n", "\r", "\f"):
            return False
    else:
        num = s
    try:
        v = float(num)
    except ValueError:
        return False
    return math.isfinite(v) and v <= 0.0


def _unread_vis_update(raw: str | None, inherited: bool) -> bool:
    if raw is None:
        return inherited
    low = _ascii_lower(_trim_svg_ws(raw))
    if low in ("hidden", "collapse"):
        return True
    if low in ("visible", "initial"):
        return False
    return inherited


def _unread_wm_update(raw: str | None, inherited: bool) -> bool:
    if raw is None:
        return inherited
    low = _ascii_lower(_trim_svg_ws(raw))
    if low in _UNREAD_VERTICAL_WMS:
        return True
    if low in _UNREAD_HORIZ_WMS:
        return False
    return inherited


def _unread_dir_update(raw: str | None, inherited: bool) -> bool:
    if raw is None:
        return inherited
    low = _ascii_lower(_trim_svg_ws(raw))
    if low == "rtl":
        return True
    if low in ("ltr", "initial"):
        return False
    return inherited


def _unread_anchor_update(raw: str | None, inherited: str) -> str:
    if raw is None:
        return inherited
    low = _ascii_lower(_trim_svg_ws(raw))
    if low in ("start", "middle", "end"):
        return low
    if low == "initial":
        return "start"
    return inherited


def _unread_parse_ws_kw(raw: str) -> bool | None:
    low = _ascii_lower(_trim_svg_ws(raw))
    if low in ("pre", "pre-wrap", "break-spaces"):
        return True
    if low in ("normal", "nowrap", "pre-line", "initial"):
        return False
    return None


def _unread_keep_ws_update(node: ET.Element, inherited: bool, in_text: bool = False) -> bool:
    tag = _strip_ns(node.tag)
    if tag in ("text", "tspan", "textPath") or (tag == "a" and in_text):
        st = node.attrib.get("style")
        if st and "white-space" in st.lower():
            imp_res: bool | None = None
            norm_res: bool | None = None
            for item in _split_css_declarations(st):
                if ":" not in item:
                    continue
                k, v = item.split(":", 1)
                if _ascii_lower(_trim_svg_ws(k)) != "white-space":
                    continue
                vt = _trim_svg_ws(v)
                stripped = _unread_strip_important(vt)
                is_imp = stripped != vt
                parsed = _unread_parse_ws_kw(stripped)
                if parsed is not None:
                    if is_imp:
                        imp_res = parsed
                    else:
                        norm_res = parsed
            if imp_res is not None:
                return imp_res
            if norm_res is not None:
                return norm_res
        ws = node.attrib.get("white-space")
        if ws is not None:
            parsed = _unread_parse_ws_kw(_unread_strip_important(ws))
            if parsed is not None:
                return parsed
    xs = node.attrib.get("{http://www.w3.org/XML/1998/namespace}space") or node.attrib.get("xml:space")
    if xs is not None:
        low = _ascii_lower(_trim_svg_ws(xs))
        if low == "preserve":
            return True
        if low == "default":
            return False
    return inherited


def _unread_has_decor(raw: str | None) -> bool:
    if not raw:
        return False
    return any(t in ("underline", "overline", "line-through") for t in _split_svg_ws(_ascii_lower(raw)))


def _unread_has_line_through(raw: str | None) -> bool:
    if not raw:
        return False
    return any(t == "line-through" for t in _split_svg_ws(_ascii_lower(raw)))


def _unread_paint_order_update(raw: str | None, inherited: bool) -> bool:
    if raw is None:
        return inherited
    low = _ascii_lower(_trim_svg_ws(raw))
    if not low or low in ("inherit", "unset", "revert"):
        return inherited
    if low == "initial":
        return False
    norm = _normalize_css_paint_order(low)
    return inherited if norm is None else (norm == "stroke")


def _unread_tds_update(raw: str | None, parent_tds: str) -> str:
    if raw is None:
        return "solid"
    low = _ascii_lower(_trim_svg_ws(raw))
    if low == "inherit":
        return parent_tds
    return low if low in _CSS_TEXT_DECORATION_STYLE_WORDS else "solid"


def _unread_tdt_update(raw: str | None, parent_tdt: str) -> str:
    if raw is None:
        return "auto"
    low = _ascii_lower(_trim_svg_ws(raw))
    if low == "inherit":
        return parent_tdt
    if low in ("", "auto", "initial", "unset", "revert"):
        return "auto"
    return low if _is_valid_css_decoration_thickness(low, True) else "auto"


def _unread_fill_active_update(raw: str | None, inherited: bool) -> bool:
    if raw is None:
        return inherited
    low = _ascii_lower(_trim_svg_ws(raw))
    if not low or low in ("inherit", "unset", "revert"):
        return inherited
    return low not in ("none", "transparent")


def _unread_stroke_active_update(raw: str | None, inherited: bool) -> bool:
    if raw is None:
        return inherited
    low = _ascii_lower(_trim_svg_ws(raw))
    if not low or low in ("inherit", "unset", "revert"):
        return inherited
    return low not in ("none", "initial", "transparent")


def _unread_stroke_w_pos_update(raw: str | None, inherited: bool) -> bool:
    if raw is None:
        return inherited
    low = _ascii_lower(_trim_svg_ws(raw))
    if not low or low in ("inherit", "unset", "revert"):
        return inherited
    if low == "initial":
        return True
    parsed = _unread_parse_len(low)
    if parsed is not None:
        if parsed[0] < 0.0:
            return inherited
        return parsed[0] > 0.0
    return True


def _unread_dasharray_is_long(raw: str | None, inherited: bool) -> bool:
    if raw is None:
        return inherited
    s = _trim_svg_ws(raw)
    low = _ascii_lower(s)
    if not low or low in ("inherit", "unset", "revert"):
        return inherited
    if low in ("none", "initial"):
        return False
    toks = _split_comma_wsp(s)
    if not toks:
        return False
    parsed: list[tuple[float, str]] = []
    for tok in toks:
        lv = _unread_parse_len(tok)
        if lv is None or lv[0] < 0.0:
            return False
        parsed.append(lv)
    n = len(parsed)
    if n <= 6 or not any(v > 0.0 for v, _ in parsed):
        return False
    eff = parsed if (n % 2 == 0) else (parsed + parsed)
    eff_len = len(eff)
    for p in range(1, 7):
        cand = parsed[:p]
        cyc = cand if (p % 2 == 0) else (cand + cand)
        c = len(cyc)
        if eff_len % c == 0 and all(_unread_same_len(eff[i], cyc[i % c]) for i in range(eff_len)):
            return False
    return True


def _unread_bidi_override_update(raw: str | None, effective_rtl: bool, inherited: str | None) -> str | None:
    if raw is None:
        return inherited
    low = _ascii_lower(_trim_svg_ws(raw))
    if low in ("bidi-override", "isolate-override"):
        return "rtl" if effective_rtl else "ltr"
    if low == "plaintext":
        return "plaintext"
    if low in ("embed", "isolate"):
        return None
    return inherited


def _unread_opacity_is_partial(raw: str | None) -> bool:
    if not raw:
        return False
    v = _parse_css_alpha(_trim_svg_ws(raw))
    return v is not None and 0.0 < v < 1.0


def _unread_fs_is_zero(raw: str | None, inherited: bool) -> bool:
    if raw is None:
        return inherited
    s = _ascii_lower(_trim_svg_ws(raw))
    if not s or s in ("inherit", "unset", "revert"):
        return inherited
    parsed = _unread_parse_len(s)
    if parsed is not None:
        if parsed[0] < 0.0:
            return inherited
        return parsed[0] == 0.0
    return False


def _unread_is_combining_mark(ch: str) -> bool:
    cp = ord(ch)
    return (
        (0x0300 <= cp <= 0x036F)
        or (0x0483 <= cp <= 0x0489)
        or (0x0591 <= cp <= 0x05BD)
        or cp in (0x05BF, 0x05C1, 0x05C2, 0x05C4, 0x05C5, 0x05C7)
        or (0x0610 <= cp <= 0x061A)
        or (0x064B <= cp <= 0x065F)
        or cp == 0x0670
        or (0x06D6 <= cp <= 0x06ED)
        or (0x1AB0 <= cp <= 0x1AFF)
        or (0x1DC0 <= cp <= 0x1DFF)
        or (0x20D0 <= cp <= 0x20FF)
        or (0xFE20 <= cp <= 0xFE2F)
    )


def _unread_is_rtl_char(ch: str) -> bool:
    cp = ord(ch)
    return (
        (0x0590 <= cp <= 0x08FF)
        or (0xFB1D <= cp <= 0xFDFF)
        or (0xFE70 <= cp <= 0xFEFF)
        or (0x10800 <= cp <= 0x10FFF)
        or (0x1E800 <= cp <= 0x1EFFF)
    )


def _unread_is_ltr_char(ch: str) -> bool:
    cp = ord(ch)
    return (
        (0x0041 <= cp <= 0x005A)
        or (0x0061 <= cp <= 0x007A)
        or (0x00C0 <= cp <= 0x02AF and cp not in (0x00D7, 0x00F7))
        or (0x0370 <= cp <= 0x058F)
        or (0x0900 <= cp <= 0x1FFF)
        or (0x3040 <= cp <= 0xD7FF)
    )


def _unread_scan_text(
    text_node: ET.Element,
    vis_hidden: bool,
    vert_wm: bool,
    dir_rtl: bool,
    anchor: str,
    keep_ws: bool,
    has_decor: bool,
    here_named: dict[str, str],
    found: set[str],
    text_po: bool = False,
    has_fill: bool = True,
    has_stroke: bool = False,
    sw_pos: bool = True,
    has_strike: bool = False,
    anc_styled_decor: bool = False,
    cur_tds: str = "solid",
    cur_tdt: str = "auto",
    fs_zero: bool = False,
    da_long: bool = False,
    tf_mask: int = 0,
) -> None:
    """Detect unread text layout features (Item 276, Item 283, Item 297, Item 294, Item 289): `text_places`,
    `text_length`, `vertical_text`, `letter_order`, `blending`, `paint_order`,
    `text_line_style`, `long_dash_list`, and `text_features`. Iterative walk (safe at 20,000+ deep)."""
    ours = _settle_text_is_ours(text_node, here_named, vis_hidden)
    nodes_meta: list[dict] = []
    raw_chars: list[tuple[str, int, bool, bool]] = []

    stack: list[list] = [[
        text_node, -1, False, vis_hidden, False, vert_wm, dir_rtl, None,
        anchor, keep_ws, has_decor, False, -1, 0,
        text_po, has_fill, has_stroke, sw_pos, has_strike, anc_styled_decor, cur_tds, cur_tdt,
        fs_zero, False, da_long, tf_mask,
    ]]
    while stack:
        fr = stack[-1]
        if not fr[11]:
            fr[11] = True
            el: ET.Element = fr[0]
            tag = _strip_ns(el.tag)
            if tag not in ("text", "tspan", "textPath", "a"):
                stack.pop()
                continue
            if _ascii_lower(_trim_svg_ws(el.attrib.get("display") or "")) == "none":
                stack.pop()
                continue
            parent_nid: int = fr[1]
            in_tp: bool = fr[2]
            vh: bool = fr[3]
            oz: bool = fr[4]
            wm: bool = fr[5]
            dr: bool = fr[6]
            bov: str | None = fr[7]
            anc: str = fr[8]
            kws: bool = fr[9]
            hdec: bool = fr[10]
            po: bool = fr[14]
            hf: bool = fr[15]
            hs: bool = fr[16]
            sw: bool = fr[17]
            hst: bool = fr[18]
            sdec: bool = fr[19]
            etds: str = fr[20]
            etdt: str = fr[21]
            fsz: bool = fr[22]
            op_lt1: bool = fr[23]
            dal: bool = fr[24]
            tfm: int = fr[25]
            if el is not text_node:
                vh = _unread_vis_update(el.attrib.get("visibility"), vh)
                oz = oz or _unread_opacity_is_zero(el.attrib.get("opacity"))
                op_lt1 = op_lt1 or _unread_opacity_is_partial(el.attrib.get("opacity"))
                fsz = _unread_fs_is_zero(el.attrib.get("font-size"), fsz)
                wm = wm or _unread_wm_update(el.attrib.get("writing-mode"), wm)
                dr = _unread_dir_update(el.attrib.get("direction"), dr)
                anc = _unread_anchor_update(el.attrib.get("text-anchor"), anc)
                kws = _unread_keep_ws_update(el, kws, True)
                td_raw = el.attrib.get("text-decoration")
                own_dec = _unread_has_decor(td_raw)
                hdec = hdec or own_dec
                hst = hst or _unread_has_line_through(td_raw)
                etds = _unread_tds_update(el.attrib.get("text-decoration-style"), etds)
                etdt = _unread_tdt_update(el.attrib.get("text-decoration-thickness"), etdt)
                if own_dec and (etds != "solid" or etdt != "auto"):
                    sdec = True
                po = _unread_paint_order_update(el.attrib.get("paint-order"), po)
                hf = _unread_fill_active_update(el.attrib.get("fill"), hf)
                hs = _unread_stroke_active_update(el.attrib.get("stroke"), hs)
                sw = _unread_stroke_w_pos_update(el.attrib.get("stroke-width"), sw)
                dal = _unread_dasharray_is_long(el.attrib.get("stroke-dasharray"), dal)
                tfm = _unread_update_text_feat_mask(el, tfm)
            bov = _unread_bidi_override_update(el.attrib.get("unicode-bidi"), dr, bov)
            now_tp = in_tp or (tag == "textPath")
            nid = len(nodes_meta)
            pos_lists: dict[str, list[tuple[float, str]]] = {"x": [], "y": [], "dx": [], "dy": []}
            if tag in ("text", "tspan"):
                for p in ("x", "y", "dx", "dy"):
                    pos_lists[p] = _unread_parse_len_list(el.attrib.get(p))
            tl = _unread_parse_len(el.attrib.get("textLength")) if tag in ("text", "tspan", "textPath") else None
            la = _trim_svg_ws(el.attrib.get("lengthAdjust") or "") if tag in ("text", "tspan", "textPath") else ""
            nodes_meta.append({
                "parent": parent_nid, "tag": tag, "in_tp": now_tp,
                "vert_wm": wm, "dir_rtl": dr, "bidi_ov": bov, "anchor": anc, "has_decor": hdec,
                "vis_has_decor": False, "op_lt1": op_lt1, "da_long": dal, "tf_mask": tfm,
                "has_outline": (el is not text_node and tag in ("tspan", "textPath", "a") and _unread_outline_is_visible(el)),
                "po": po, "has_fill": hf, "has_stroke": hs and sw, "has_strike": hst, "styled_decor": sdec,
                "pos": pos_lists, "tl": tl, "la": la,
                "first_i": None, "last_i": None, "last_vis_non_ws_i": None,
                "vis_non_ws": 0,
            })
            fr[2], fr[3], fr[4], fr[5], fr[6], fr[7], fr[8], fr[9], fr[10], fr[12] = (
                now_tp, vh, oz, wm, dr, bov, anc, kws, hdec, nid
            )
            fr[14], fr[15], fr[16], fr[17], fr[18], fr[19], fr[20], fr[21], fr[22], fr[23], fr[24], fr[25] = (
                po, hf, hs, sw, hst, sdec, etds, etdt, fsz, op_lt1, dal, tfm
            )
            cur_vis = not vh and not oz and not fsz
            if el.text:
                for ch in el.text:
                    raw_chars.append((ch, nid, cur_vis, kws))
        else:
            el = fr[0]
            cidx: int = fr[13]
            nid = fr[12]
            cur_vis = not fr[3] and not fr[4] and not fr[22]
            kws = fr[9]
            if cidx > 0:
                prev_child = el[cidx - 1]
                if prev_child.tail:
                    for ch in prev_child.tail:
                        raw_chars.append((ch, nid, cur_vis, kws))
            if cidx < len(el):
                fr[13] = cidx + 1
                stack.append([
                    el[cidx], nid, fr[2], fr[3], fr[4], fr[5], fr[6], fr[7],
                    fr[8], fr[9], fr[10], False, -1, 0,
                    fr[14], fr[15], fr[16], fr[17], fr[18], fr[19], fr[20], fr[21],
                    fr[22], fr[23], fr[24], fr[25],
                ])
            else:
                stack.pop()

    chars: list[tuple[str, int, bool, bool]] = []
    after_sp = False
    for ch, lnid, vis, kws in raw_chars:
        if kws:
            chars.append((ch, lnid, vis, True))
            after_sp = False
        elif ch in (" ", "\t", "\n", "\r"):
            if not after_sp:
                chars.append((" ", lnid, vis, False))
                after_sp = True
        else:
            chars.append((ch, lnid, vis, False))
            after_sp = False
    while chars and not chars[0][3] and chars[0][0] == " ":
        chars.pop(0)
    while chars and not chars[-1][3] and chars[-1][0] == " ":
        chars.pop()
    if not chars:
        return

    n_chars = len(chars)
    rtl_ov_total = 0
    rtl_ov_vis_non_ws = 0
    ltr_ov_total = 0
    ltr_ov_vis_non_ws = 0
    ltr_ov_has_rtl_script = False
    po_seen_stroke = False
    po_seen_normal = False
    po_diff_painted = False
    any_vis_fill = False
    any_vis_stroke = False
    any_vis_strike = False

    for idx, (ch, lnid, vis, _kws) in enumerate(chars):
        non_ws = ch not in (" ", "\t", "\n", "\r")
        leaf = nodes_meta[lnid]
        if leaf["first_i"] is None:
            leaf["first_i"] = idx
        leaf["last_i"] = idx
        if vis:
            if leaf["has_outline"]:
                found.add("css_box")
            if leaf["has_decor"]:
                leaf["vis_has_decor"] = True
            if leaf["op_lt1"] and (leaf["has_fill"] or leaf["has_stroke"]) and (non_ws or leaf["has_decor"]):
                found.add("blending")
            if non_ws:
                leaf["vis_non_ws"] += 1
                leaf["last_vis_non_ws_i"] = idx
                if leaf["vert_wm"]:
                    found.add("vertical_text")
                if leaf["tf_mask"] and (leaf["has_fill"] or leaf["has_stroke"]):
                    found.add("text_features")
                if leaf["styled_decor"]:
                    found.add("text_line_style")
                if leaf["po"]:
                    po_seen_stroke = True
                else:
                    po_seen_normal = True
                if leaf["has_fill"]:
                    any_vis_fill = True
                if leaf["has_stroke"]:
                    any_vis_stroke = True
                    if leaf["da_long"]:
                        found.add("long_dash_list")
                if leaf["has_strike"]:
                    any_vis_strike = True
                if leaf["po"] != text_po and leaf["has_fill"] and leaf["has_stroke"]:
                    po_diff_painted = True
        bov = leaf["bidi_ov"]
        if bov == "rtl":
            rtl_ov_total += 1
            if vis and non_ws:
                rtl_ov_vis_non_ws += 1
        elif bov == "ltr":
            ltr_ov_total += 1
            if vis and non_ws:
                ltr_ov_vis_non_ws += 1
            if _unread_is_rtl_char(ch):
                ltr_ov_has_rtl_script = True

    if po_seen_stroke and po_seen_normal and po_diff_painted:
        found.add("paint_order")
    elif po_seen_stroke and not po_seen_normal and any_vis_fill and any_vis_stroke and any_vis_strike:
        found.add("paint_order")

    if rtl_ov_total >= 2 and rtl_ov_vis_non_ws >= 1:
        found.add("letter_order")
    if ltr_ov_total >= 2 and ltr_ov_vis_non_ws >= 1 and ltr_ov_has_rtl_script:
        found.add("letter_order")

    for nid in range(len(nodes_meta) - 1, 0, -1):
        m = nodes_meta[nid]
        if m["first_i"] is None:
            continue
        p = nodes_meta[m["parent"]]
        if p["first_i"] is None or m["first_i"] < p["first_i"]:
            p["first_i"] = m["first_i"]
        if p["last_i"] is None or m["last_i"] > p["last_i"]:
            p["last_i"] = m["last_i"]
        if m["last_vis_non_ws_i"] is not None:
            if p["last_vis_non_ws_i"] is None or m["last_vis_non_ws_i"] > p["last_vis_non_ws_i"]:
                p["last_vis_non_ws_i"] = m["last_vis_non_ws_i"]
        if m["vis_has_decor"]:
            p["vis_has_decor"] = True
        p["vis_non_ws"] += m["vis_non_ws"]

    starts_x = [False] * n_chars
    starts_x[0] = True
    starts_y = [False] * n_chars
    starts_y[0] = True
    has_multi: dict[str, bool] = {"x": False, "y": False, "dx": False, "dy": False}
    for m in nodes_meta:
        if m["tag"] in ("text", "tspan") and m["first_i"] is not None:
            for prop in ("x", "y", "dx", "dy"):
                if len(m["pos"][prop]) >= 2:
                    has_multi[prop] = True
            if m["tag"] == "tspan" and not m["in_tp"]:
                if m["pos"]["x"]:
                    starts_x[m["first_i"]] = True
                if m["pos"]["y"]:
                    starts_y[m["first_i"]] = True

    chunk_id = [0] * n_chars
    line_start_at = [0] * n_chars
    chunk_first_vnw: list[int | None] = []
    chunk_last_vnw: list[int | None] = []
    chunk_rtl_info: list[list] = []  # [has_rtl_dir, has_rtl_ch, has_ltr_or_dig, first_nonws_neutral, last_nonws_neutral, pt_first_strong]
    cid = -1
    cur_line_start = 0
    for idx, (ch, lnid, vis, _kws) in enumerate(chars):
        if starts_x[idx]:
            cid += 1
            cur_line_start = idx
            chunk_first_vnw.append(None)
            chunk_last_vnw.append(None)
            chunk_rtl_info.append([False, False, False, False, False, 0])
        chunk_id[idx] = cid
        line_start_at[idx] = cur_line_start
        if vis and ch not in (" ", "\t", "\n", "\r"):
            if chunk_first_vnw[cid] is None:
                chunk_first_vnw[cid] = idx
            chunk_last_vnw[cid] = idx
            if not _unread_is_combining_mark(ch):
                info = chunk_rtl_info[cid]
                is_r = _unread_is_rtl_char(ch)
                is_ltr_strong = _unread_is_ltr_char(ch)
                is_l = is_ltr_strong or ("0" <= ch <= "9")
                if nodes_meta[lnid]["bidi_ov"] == "plaintext":
                    if info[5] == 0:
                        if is_r:
                            info[5] = 1
                        elif is_ltr_strong:
                            info[5] = -1
                    if info[5] == 1:
                        info[0] = True
                elif nodes_meta[lnid]["dir_rtl"]:
                    info[0] = True
                is_neut = not is_r and not is_l
                if not info[1] and not info[2] and not info[3] and not info[4]:
                    info[3] = is_neut
                info[4] = is_neut
                if is_r:
                    info[1] = True
                if is_l:
                    info[2] = True

    for has_rtl_dir, has_rtl_ch, has_ltr_or_dig, first_neut, last_neut, _pt_fs in chunk_rtl_info:
        if has_rtl_dir and ((has_rtl_ch and has_ltr_or_dig) or ((has_rtl_ch or has_ltr_or_dig) and (first_neut or last_neut))):
            found.add("letter_order")

    def _anchor_resets_chunk(m_node: dict, s_idx: int) -> bool:
        ls_leaf = nodes_meta[chars[line_start_at[s_idx]][1]]
        cur_leaf = nodes_meta[chars[s_idx][1]]
        for cand in (m_node, ls_leaf, cur_leaf):
            if cand["anchor"] != "start" or cand["dir_rtl"]:
                return True
        return False

    for m in nodes_meta:
        if m["tl"] is not None and m["tl"][0] > 0.0 and m["first_i"] is not None:
            fi = m["first_i"]
            li = m["last_i"]
            total_in_m = li - fi + 1
            if m["vis_non_ws"] >= 1:
                if m["la"] == "spacingAndGlyphs":
                    found.add("text_length")
                elif total_in_m >= 2:
                    if (
                        m["vis_non_ws"] >= 2
                        or (m["last_vis_non_ws_i"] is not None and m["last_vis_non_ws_i"] > fi)
                        or m["vis_has_decor"]
                        or m["anchor"] != "start"
                        or m["dir_rtl"]
                    ):
                        found.add("text_length")
            elif m["la"] == "spacingAndGlyphs" or total_in_m >= 2:
                cid_end = chunk_id[li]
                cid_start = chunk_id[fi]
                if (
                    (chunk_last_vnw[cid_end] is not None and chunk_last_vnw[cid_end] > li)
                    or (
                        chunk_first_vnw[cid_start] is not None
                        and chunk_first_vnw[cid_start] < fi
                        and _anchor_resets_chunk(m, fi)
                    )
                ):
                    found.add("text_length")

    has_vis_x = [False] * n_chars
    has_vis_y = [False] * n_chars
    next_vis_x = False
    next_vis_y = False
    for j in range(n_chars - 1, -1, -1):
        vis_j = False
        if chars[j][2]:
            leaf = nodes_meta[chars[j][1]]
            if (
                chars[j][0] not in (" ", "\t", "\n", "\r")
                or leaf["has_decor"]
                or (chunk_first_vnw[chunk_id[j]] is not None and _anchor_resets_chunk(leaf, j))
            ):
                vis_j = True
        vx = vis_j or next_vis_x
        vy = vis_j or next_vis_y
        has_vis_x[j] = vx
        has_vis_y[j] = vy
        next_vis_x = False if starts_x[j] else vx
        next_vis_y = False if starts_y[j] else vy

    for prop in ("x", "y", "dx", "dy"):
        if not has_multi[prop]:
            continue
        owner: list[tuple[int, tuple[float, str]] | None] = [None] * n_chars
        for nid, m in enumerate(nodes_meta):
            if m["tag"] not in ("text", "tspan") or m["first_i"] is None:
                continue
            vals = m["pos"][prop]
            if not vals:
                continue
            fi = m["first_i"]
            li = m["last_i"]
            for k, val in enumerate(vals):
                idx = fi + k
                if idx > li:
                    break
                owner[idx] = (nid, val)
        prev_eff_y: list[tuple[float, str] | None] = []
        prev_y_has_dy: list[bool] = []
        if prop == "y":
            dy_owner: list[tuple[float, str] | None] = [None] * n_chars
            for m in nodes_meta:
                if m["tag"] not in ("text", "tspan") or m["first_i"] is None:
                    continue
                dvals = m["pos"]["dy"]
                if not dvals:
                    continue
                fi = m["first_i"]
                li = m["last_i"]
                for k, val in enumerate(dvals):
                    idx = fi + k
                    if idx > li:
                        break
                    dy_owner[idx] = val
            prev_eff_y = [None] * n_chars
            prev_y_has_dy = [False] * n_chars
            cur_y: tuple[float, str] | None = None
            cur_y_dy = False
            for idx in range(n_chars):
                prev_eff_y[idx] = cur_y
                prev_y_has_dy[idx] = cur_y_dy
                if owner[idx] is not None:
                    cur_y = owner[idx][1]
                    cur_y_dy = False
                if dy_owner[idx] is not None and abs(dy_owner[idx][0]) > 1e-6:
                    cur_y_dy = True
        reset_arr = starts_x if prop in ("x", "dx") else starts_y
        has_vis_arr = has_vis_x if prop in ("x", "dx") else has_vis_y
        for nid, m in enumerate(nodes_meta):
            if m["tag"] not in ("text", "tspan") or m["first_i"] is None:
                continue
            vals = m["pos"][prop]
            if len(vals) < 2:
                continue
            fi = m["first_i"]
            li = m["last_i"]
            for k in range(1, len(vals)):
                idx = fi + k
                if idx > li:
                    break
                ow = owner[idx]
                if ow is None or ow[0] != nid:
                    continue
                if _unread_is_combining_mark(chars[idx][0]) and (
                    prop in ("x", "y") or idx + 1 >= n_chars or reset_arr[idx + 1] or not has_vis_arr[idx + 1]
                ):
                    continue
                if not has_vis_arr[idx]:
                    continue
                if prop == "x":
                    found.add("text_places")
                elif prop == "y":
                    if nodes_meta[chars[idx][1]]["in_tp"]:
                        continue
                    py_prev = prev_eff_y[idx]
                    if (
                        (not _unread_same_len(vals[k], py_prev) if py_prev is not None else not _unread_same_len(vals[k], vals[0]))
                        or prev_y_has_dy[idx]
                        or (not m["in_tp"] and has_vis_x[idx] and _anchor_resets_chunk(m, idx))
                    ):
                        found.add("text_places")
                elif abs(vals[k][0]) > 1e-6:
                    found.add("text_places")

    for m in nodes_meta:
        if m["tag"] != "tspan" or m["first_i"] is None:
            continue
        s = m["first_i"]
        if m["in_tp"] and m["pos"]["x"] and s > 0 and nodes_meta[chars[s - 1][1]]["in_tp"]:
            if has_vis_x[s]:
                found.add("text_places")
        dx_vals = m["pos"]["dx"]
        if not dx_vals or abs(dx_vals[0][0]) <= 1e-6:
            continue
        if starts_x[s]:
            continue
        if ours and not m["in_tp"] and len(dx_vals) == 1 and dx_vals[0][1] == "em":
            continue
        if has_vis_x[s]:
            found.add("text_places")

    for m in nodes_meta:
        if m["tag"] != "tspan" or m["in_tp"] or m["first_i"] is None:
            continue
        if not m["pos"]["y"]:
            continue
        s = m["first_i"]
        if starts_x[s]:
            continue
        if not has_vis_x[s]:
            continue
        if _anchor_resets_chunk(m, s):
            found.add("text_places")


def _svg_unread_parts_counted(svg: str) -> tuple[list[str], int, int]:
    try:
        root = _et_fromstring(_svg_for_parser(svg))
    except ET.ParseError:
        return ([], 0, 0)

    external_imports: list[bool] = []
    keyframes: set[str] = set()
    _strip_css_only_xml_attrs(root, keep_text_transform=False)
    _apply_css_only(root, external_import_out=external_imports, include_unread_css=True, keyframes_out=keyframes)
    flat = _flatten_deep_groups(root)
    pattern_ids: set[str] = set()
    gradient_ids: set[str] = set()
    clip_ids: set[str] = set()
    mask_ids: set[str] = set()
    filter_ids: set[str] = set()
    marker_ids: set[str] = set()
    by_id: dict[str, ET.Element] = {}
    total_nodes = 0
    for node in root.iter():
        total_nodes += 1
        nid = node.attrib.get("id")
        if nid and nid not in by_id:
            by_id[nid] = node
            ntag = _strip_ns(node.tag)
            if ntag == "pattern":
                pattern_ids.add(nid)
            elif ntag in ("linearGradient", "radialGradient"):
                gradient_ids.add(nid)
            elif ntag == "clipPath":
                clip_ids.add(nid)
            elif ntag == "mask":
                mask_ids.add(nid)
            elif ntag == "filter":
                filter_ids.add(nid)
            elif ntag == "marker":
                marker_ids.add(nid)

    found: set[str] = set()
    if external_imports:
        found.add("external_stylesheet")
    if flat["flattened"]:
        found.add("deep_groups")
    if flat["dropped_clip"]:
        found.add("clip_path")
    if flat["dropped_mask"]:
        found.add("mask")
    if flat["dropped_filter"]:
        found.add("filter")
    _CSS_IMG_FUNCS = (
        "linear-gradient(", "radial-gradient(", "conic-gradient(",
        "repeating-linear-gradient(", "repeating-radial-gradient(",
        "repeating-conic-gradient(", "image-set(", "cross-fade(", "element(",
    )

    def _split_top_level_commas(s: str) -> list[str]:
        parts: list[str] = []
        depth = 0
        in_q: str | None = None
        start = 0
        i = 0
        n = len(s)
        while i < n:
            ch = s[i]
            if in_q is not None:
                if ch == "\\" and i + 1 < n:
                    i += 2
                    continue
                if ch == in_q:
                    in_q = None
            elif ch in ("'", '"'):
                in_q = ch
            elif ch == "(":
                depth += 1
            elif ch == ")":
                if depth > 0:
                    depth -= 1
            elif ch == "," and depth == 0:
                parts.append(s[start:i])
                start = i + 1
            i += 1
        parts.append(s[start:])
        return parts

    def _unread_mask_has_effect(raw: str) -> bool:
        for layer in _split_top_level_commas(raw):
            tokens, _ = _mask_layer_tokens(layer)
            if not tokens:
                continue
            for t in tokens:
                low = _ascii_lower(t)
                if low in ("none", "initial", "inherit", "unset", "revert"):
                    continue
                if low.startswith(_CSS_IMG_FUNCS):
                    return True
                if low.startswith("url(") and t.endswith(")"):
                    inner = _trim_svg_ws(t[4:-1])
                    if len(inner) >= 2 and inner[0] == inner[-1] and inner[0] in ("'", '"'):
                        inner = _trim_svg_ws(inner[1:-1])
                    if not inner:
                        continue
                    if inner.startswith("#"):
                        frag = inner[1:]
                        if frag and (frag in mask_ids or _unread_percent_decode(frag) in mask_ids):
                            return True
                    else:
                        return True
        return False

    def _unread_subtree_has_blend(start_node: ET.Element, is_use: bool) -> bool:
        stack_b: list[tuple[ET.Element, bool]] = []
        seen_use: set[str] = set()
        if is_use:
            if "href" in start_node.attrib:
                uh = start_node.attrib["href"]
            elif f"{{{_XLINK_NS}}}href" in start_node.attrib:
                uh = start_node.attrib[f"{{{_XLINK_NS}}}href"]
            else:
                uh = start_node.attrib.get("xlink:href", "")
            tid = _link_fragment_id(uh)
            if tid is not None and tid in by_id:
                seen_use.add(tid)
                stack_b.append((by_id[tid], True))
        else:
            for ch in start_node:
                stack_b.append((ch, False))
        while stack_b:
            cur, via_use = stack_b.pop()
            ctag = _strip_ns(cur.tag)
            if not via_use and ctag in _UNREAD_NON_RENDERED_CONTAINERS:
                continue
            if _ascii_lower(_trim_svg_ws(cur.attrib.get("display") or "")) == "none":
                continue
            if _unread_opacity_is_zero(cur.attrib.get("opacity")):
                continue
            cmbm = _ascii_lower(_trim_svg_ws(cur.attrib.get("mix-blend-mode") or ""))
            if cmbm and cmbm != "normal":
                return True
            for ch in cur:
                stack_b.append((ch, False))
            if ctag == "use":
                if "href" in cur.attrib:
                    uh = cur.attrib["href"]
                elif f"{{{_XLINK_NS}}}href" in cur.attrib:
                    uh = cur.attrib[f"{{{_XLINK_NS}}}href"]
                else:
                    uh = cur.attrib.get("xlink:href", "")
                tid = _link_fragment_id(uh)
                if tid is not None and tid in by_id and tid not in seen_use:
                    seen_use.add(tid)
                    stack_b.append((by_id[tid], True))
        return False

    visited_refs: set[tuple] = set()
    visited_masks: set[str] = set()
    max_visits = max(total_nodes * 10, 64)
    init_tctx = (False, False, False, False, False, "start", False, False, False, False, False, False, True, False, True, False, False, "solid", "auto", False, False, 0, False)
    worklist: list[tuple[ET.Element, bool, bool, bool, bool, tuple]] = [(root, False, False, False, False, init_tctx)]
    visits = 0

    while worklist:
        node, in_use_target, in_mask, inherited_ws, in_text, tctx = worklist.pop()
        visits += 1
        if visits > max_visits:
            break
        tag = _strip_ns(node.tag)
        if not in_use_target and tag in _UNREAD_NON_RENDERED_CONTAINERS:
            continue
        ws_state = _unread_word_spacing_state(node.attrib.get("word-spacing"))
        eff_ws = inherited_ws if ws_state is None else ws_state
        now_in_text = in_text or tag in ("text", "tspan", "textPath")
        dn, oz, vh, wm, dr, anc, kws, hdec, dbl, hdir, pstr, parent_iso, hf, hs, sw, hst, sdec, pt_tds, pt_tdt, fsz, dal, tfm, shpr = tctx
        dn = dn or (_ascii_lower(_trim_svg_ws(node.attrib.get("display") or "")) == "none")
        oz = oz or _unread_opacity_is_zero(node.attrib.get("opacity"))
        fsz = _unread_fs_is_zero(node.attrib.get("font-size"), fsz)
        dal = _unread_dasharray_is_long(node.attrib.get("stroke-dasharray"), dal)
        vh = _unread_vis_update(node.attrib.get("visibility"), vh)
        wm = _unread_wm_update(node.attrib.get("writing-mode"), wm)
        dr = _unread_dir_update(node.attrib.get("direction"), dr)
        anc = _unread_anchor_update(node.attrib.get("text-anchor"), anc)
        kws = _unread_keep_ws_update(node, kws, now_in_text)
        td_raw = node.attrib.get("text-decoration")
        own_dec = _unread_has_decor(td_raw)
        hdec = hdec or own_dec
        hst = hst or _unread_has_line_through(td_raw)
        etds = _unread_tds_update(node.attrib.get("text-decoration-style"), pt_tds)
        etdt = _unread_tdt_update(node.attrib.get("text-decoration-thickness"), pt_tdt)
        if own_dec and (etds != "solid" or etdt != "auto"):
            sdec = True
        if "dominant-baseline" in node.attrib:
            dbl = True
        if "direction" in node.attrib:
            hdir = True
        pstr = _unread_paint_order_update(node.attrib.get("paint-order"), pstr)
        hf = _unread_fill_active_update(node.attrib.get("fill"), hf)
        hs = _unread_stroke_active_update(node.attrib.get("stroke"), hs)
        sw = _unread_stroke_w_pos_update(node.attrib.get("stroke-width"), sw)
        tfm = _unread_update_text_feat_mask(node, tfm)
        shpr = _unread_shape_rend_update(node.attrib.get("shape-rendering"), shpr)
        iso_attr = _ascii_lower(_trim_svg_ws(node.attrib.get("isolation") or ""))
        eff_iso = parent_iso if iso_attr == "inherit" else (iso_attr == "isolate")
        next_tctx = (dn, oz, vh, wm, dr, anc, kws, hdec, dbl, hdir, pstr, eff_iso, hf, hs, sw, hst, sdec, etds, etdt, fsz, dal, tfm, shpr)
        if not dn and not oz and not vh and tag in ("path", "rect", "circle", "ellipse", "line", "polyline", "polygon"):
            if hs and sw and dal:
                found.add("long_dash_list")
            if shpr and (hf or (hs and sw)) and _unread_node_has_drawn_box(node, kws):
                found.add("css_box")
        if not dn and not oz:
            if not vh:
                if node is root and _unread_root_box_is_visible(node):
                    found.add("css_box")
                if not in_text and tag not in ("tspan", "textPath"):
                    if _unread_outline_is_visible(node) and _unread_node_has_drawn_box(node, kws):
                        found.add("css_box")
                    if _unread_offset_has_path(node) and _unread_node_has_drawn_box(node, kws):
                        found.add("motion_path")
                if _unread_animation_matches_keyframes(node, keyframes):
                    found.add("animation")
                cp_self = _trim_svg_ws(node.attrib.get("clip-path") or "")
                if cp_self and _ascii_lower(cp_self) not in ("none", "initial", "inherit", "unset", "revert") and _is_valid_css_clip_path(cp_self) and not _clip_path_has_url(cp_self):
                    found.add("clip_path")
                for wmk in ("_u_-webkit-mask", "_u_-webkit-mask-image"):
                    wmv = _trim_svg_ws(node.attrib.get(wmk) or "")
                    if wmv:
                        wml = _ascii_lower(wmv)
                        if wml not in ("none", "initial", "inherit", "unset", "revert", "revert-layer") and _unread_mask_has_effect(wmv):
                            found.add("mask")
                        elif wml in ("none", "initial", "unset", "revert"):
                            m_cur = _trim_svg_ws(node.attrib.get("mask") or "")
                            if m_cur and _ascii_lower(m_cur) not in ("none", "initial", "inherit", "unset", "revert", "revert-layer") and _unread_mask_has_effect(m_cur):
                                found.add("mask")
            mbm = _ascii_lower(_trim_svg_ws(node.attrib.get("mix-blend-mode") or ""))
            if mbm == "plus-lighter":
                found.add("blending")
            elif tag == "tspan" and mbm and mbm != "normal":
                found.add("blending")
            if node is not root and tag in ("g", "a", "switch", "svg", "use", "symbol") and (not mbm or mbm == "normal"):
                cp_raw = _trim_svg_ws(node.attrib.get("clip-path") or "")
                broken_clip = False
                if cp_raw and _clip_path_has_url(cp_raw):
                    cid = _clip_path_url_id(cp_raw)
                    if cid is None or (cid not in clip_ids and _unread_percent_decode(cid) not in clip_ids):
                        broken_clip = True
                m_raw = _trim_svg_ws(node.attrib.get("mask") or "")
                broken_mask = False
                if _jas_get(node, "mask") is None and m_raw and _mask_has_url(m_raw):
                    layers_m = _split_top_level_commas(m_raw)
                    mid_m = _mask_url_id(layers_m[0]) if layers_m else None
                    if mid_m is None or (mid_m not in mask_ids and _unread_percent_decode(mid_m) not in mask_ids):
                        broken_mask = True
                iso_unpainted = (eff_iso and _jas_get(node, "isolated-blending") != "true") or broken_clip or broken_mask
                if iso_unpainted and _unread_subtree_has_blend(node, is_use=(tag == "use")):
                    found.add("blending")
        if tag == "image":
            found.add("image")
        elif tag in _UNREAD_EMBEDDED_TAGS:
            found.add("foreign_object")
        elif tag in _UNREAD_ANIMATION_TAGS:
            found.add("animation")
        if eff_ws and (tag in ("text", "tspan", "textPath") or (in_text and tag == "a")) and _unread_text_has_word_sep(node, tag):
            found.add("word_spacing")
        if tag == "text" and not in_text and not dn and not oz:
            here_named: dict[str, str] = {}
            if dbl:
                here_named["dominant-baseline"] = "1"
            if hdir:
                here_named["direction"] = "1"
            if pstr:
                here_named["paint-order"] = "stroke"
            _unread_scan_text(node, vh, wm, dr, anc, kws, hdec, here_named, found, pstr, hf, hs, sw, hst, sdec, etds, etdt, fsz, dal, tfm)

        filt_val = node.attrib.get("filter")
        if _unread_url_matches(filt_val, filter_ids) or _unread_filter_has_func(filt_val):
            found.add("filter")
        for mk in ("marker", "marker-start", "marker-mid", "marker-end"):
            if _unread_url_matches(node.attrib.get(mk), marker_ids):
                found.add("marker")
        for pk in ("fill", "stroke"):
            val = node.attrib.get(pk)
            if val:
                uid = _unread_extract_url_id(val)
                if uid and uid in pattern_ids:
                    found.add("pattern")
                if in_mask and tag in ("text", "tspan", "textPath") and uid and uid in gradient_ids:
                    found.add("mask")

        m_img = _trim_svg_ws(node.attrib.get("mask-image") or "")
        if m_img:
            if _unread_mask_has_effect(m_img):
                found.add("mask")
            elif not dn and not oz and not vh and _ascii_lower(m_img) in ("none", "initial", "unset", "revert"):
                m_cur_i = _trim_svg_ws(node.attrib.get("mask") or "")
                if m_cur_i and _ascii_lower(m_cur_i) not in ("none", "initial", "inherit", "unset", "revert", "revert-layer") and _unread_mask_has_effect(m_cur_i):
                    found.add("mask")
        m_val = _trim_svg_ws(node.attrib.get("mask") or "")
        if m_val and _ascii_lower(m_val) not in ("none", "initial", "inherit", "unset", "revert") and _is_valid_css_mask_value(m_val, allow_unitless=True):
            layers = _split_top_level_commas(m_val)
            mid = _mask_url_id(layers[0])
            if mid is not None:
                if mid in mask_ids and not _is_jas_saved_mask(by_id[mid]) and mid not in visited_masks:
                    visited_masks.add(mid)
                    worklist.append((by_id[mid], True, True, eff_ws, False, init_tctx))
                if len(layers) > 1 and any(_unread_mask_has_effect(layer) for layer in layers[1:]):
                    found.add("mask")
            elif _unread_mask_has_effect(m_val):
                found.add("mask")

        children = list(node)
        for child in reversed(children):
            worklist.append((child, False, in_mask, eff_ws, now_in_text, next_tctx))
        if tag == "use":
            if "href" in node.attrib:
                u_href = node.attrib["href"]
            elif f"{{{_XLINK_NS}}}href" in node.attrib:
                u_href = node.attrib[f"{{{_XLINK_NS}}}href"]
            else:
                u_href = node.attrib.get("xlink:href", "")
            tid = _link_fragment_id(u_href)
            if tid is not None:
                ref_key = (tid, eff_ws, now_in_text, next_tctx)
                if tid in by_id and ref_key not in visited_refs:
                    visited_refs.add(ref_key)
                    worklist.append((by_id[tid], True, in_mask, eff_ws, now_in_text, next_tctx))

    return ([k for k in _UNREAD_ORDER if k in found], visits, total_nodes)


def svg_unread_parts(svg: str) -> list[str]:
    """Return canonical unread feature keys actually used in the SVG drawing
    (row 552, first half). Unused definitions inside ``<defs>`` are ignored.
    Mirrors Rust ``svg_unread_parts`` and Swift ``svgUnreadParts``."""
    return _svg_unread_parts_counted(svg)[0]
