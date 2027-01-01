"""The field-scoped Character-panel apply law — the spec's executable meaning.

A Character-panel edit NAMES the field the user just committed. Only the
attribute group that field owns is taken from panel state; every other
character attribute is preserved from the element being edited, PER
ELEMENT. And where a group is fed by more than one panel field, the fields
the user did NOT commit are read from THE ELEMENT too — see
:data:`MULTI_FIELD_GROUPS`.

Before CHARPANEL (2026-07-25) every implementation rebuilt the WHOLE
character attribute set from panel state on any Character-panel write, so
nudging Tracking on a 30pt bold italic underlined Georgia run reset it to
the panel's 12pt sans-serif defaults — sixteen attributes clobbered by one
edit. This is the same defect class STROKEWIDTH fixed in the Stroke panel,
over more fields; the Swift port had a partial mitigation (the panel view
pushed its live selection mirror into panel state before the edit landed)
which the Rust port lacked entirely, so the two ports also disagreed. JYH's
repro is pinned as the first vector of
``test_fixtures/character_apply/panel_edit.json``, which gates this module
alongside the Rust ``character_with_group`` (jas_dioxus
``workspace/app_state.rs``) and the Swift ``characterWithGroup``
(``Interpreter/CharacterPanelSync.swift``). The English law lives in
``transcripts/CHARACTER.md``.

The ports spell this module's :func:`character_with_field` as
``character_with_group(base, panel, group)``, because their group enum
carries the committed field for the three multi-field groups; Python has no
such tagged group, so the field key IS the parameter. The two spellings are
the same function.

This module is deliberately PURE and dict-shaped. A character state is a
flat attribute map (:data:`CHARACTER_ATTRS`) using the language-neutral
names the conformance fixture uses — the SVG/CSS attribute names the Text /
TextPath element stores — so the law can be stated and gated without the
reference depending on any port's element type.

Unlike the Stroke panel there is NO flat-global spelling to normalize: every
Character control binds ``panel.<field>`` only (``workspace/panels/
character.yaml``), so a field key needs no ``stroke_``-style prefix strip.

The platform BRIDGE beside this law is
:func:`workspace_interpreter.effects.apply_character_panel_to_selection`,
mirroring the Stroke law's — the bridge is where the Stroke law's one
reference-only divergence (a lossy colour round trip) hid, so Character gets
a reference gate at that level too. Anything that applies a Character edit
must route through :func:`character_with_field` rather than re-deriving the
mapping.
"""

from __future__ import annotations

from typing import Any

# ---------------------------------------------------------------------------
# The character attribute map
# ---------------------------------------------------------------------------

#: Every character attribute a Character-panel edit can reach, with the
#: value a plain 12pt element carries. Also the canonical key ORDER and the
#: default source for :func:`normalize_character`.
#:
#: These are ELEMENT attributes (SVG / CSS names, per CHARACTER.md's
#: attribute-mapping table), not panel fields: the panel's ``leading`` field
#: writes ``line_height``, its ``tracking`` field writes ``letter_spacing``,
#: and its ``style_name`` dropdown writes the ``font_weight`` /
#: ``font_style`` pair. Empty string is the identity value for every string
#: attribute (CHARACTER.md's identity-omission rule: a default is stored as
#: absence).
CHARACTER_DEFAULTS: dict[str, Any] = {
    "font_family": "sans-serif",
    "font_size": 12.0,
    "font_weight": "normal",
    "font_style": "normal",
    "text_decoration": "",
    "text_transform": "",
    "font_variant": "",
    "baseline_shift": "",
    "line_height": "",
    "letter_spacing": "",
    "xml_lang": "",
    "aa_mode": "",
    "rotate": "",
    "horizontal_scale": "",
    "vertical_scale": "",
    "kerning": "",
    # No Break: whether every piece with letters has it. A text has no such
    # attribute of its own; its pieces do.
    "no_break": False,
}

CHARACTER_ATTRS: tuple[str, ...] = tuple(CHARACTER_DEFAULTS)


def normalize_character(attrs: dict[str, Any] | None) -> dict[str, Any]:
    """A full attribute map: ``attrs``'s keys over the plain-12pt defaults.

    ``None`` becomes the plain element. ``font_size`` is coerced to float so
    equality does not depend on int-vs-float.
    """
    out = dict(CHARACTER_DEFAULTS)
    if attrs:
        for k, v in attrs.items():
            if k in CHARACTER_DEFAULTS:
                out[k] = v
    out["font_size"] = float(out["font_size"])
    out["no_break"] = bool(out["no_break"])
    for k, v in out.items():
        if k not in ("font_size", "no_break"):
            out[k] = "" if v is None else str(v)
    return out


# ---------------------------------------------------------------------------
# The groups
# ---------------------------------------------------------------------------

# Group names. One per set of attributes that must move together.
FONT_FAMILY = "font_family"
STYLE = "style"
FONT_SIZE = "font_size"
LEADING = "leading"
KERNING = "kerning"
TRACKING = "tracking"
VERTICAL_SCALE = "vertical_scale"
HORIZONTAL_SCALE = "horizontal_scale"
BASELINE_SHIFT = "baseline_shift"
ROTATION = "rotation"
CASE = "case"
DECORATION = "decoration"
LANGUAGE = "language"
AA_MODE = "aa_mode"
NO_BREAK = "no_break"

#: Group -> the element attributes it writes. A group is a single attribute
#: except where one panel control genuinely cannot write one attribute at a
#: time; those three cases are spelled out in
#: :data:`CHARACTER_EDIT_GROUPS`'s docstring.
CHARACTER_GROUP_ATTRS: dict[str, frozenset[str]] = {
    FONT_FAMILY: frozenset({"font_family"}),
    STYLE: frozenset({"font_weight", "font_style"}),
    FONT_SIZE: frozenset({"font_size"}),
    LEADING: frozenset({"line_height"}),
    KERNING: frozenset({"kerning"}),
    TRACKING: frozenset({"letter_spacing"}),
    VERTICAL_SCALE: frozenset({"vertical_scale"}),
    HORIZONTAL_SCALE: frozenset({"horizontal_scale"}),
    BASELINE_SHIFT: frozenset({"baseline_shift"}),
    ROTATION: frozenset({"rotate"}),
    CASE: frozenset({"text_transform", "font_variant"}),
    DECORATION: frozenset({"text_decoration"}),
    LANGUAGE: frozenset({"xml_lang"}),
    AA_MODE: frozenset({"aa_mode"}),
    NO_BREAK: frozenset({"no_break"}),
}

#: Character-panel field key -> the attribute group it owns. A field absent
#: from this table owns no element attribute, so editing it writes NOTHING
#: to the document — not even an undo step.
#:
#: The grouping is stated HERE, explicitly, because the reference is the
#: contract: the ports mirror this table rather than the reverse. Three
#: groups are wider than a single attribute, and all three are forced by the
#: panel's own control shape:
#:
#: * ``style_name`` is ONE dropdown whose four entries (Regular / Italic /
#:   Bold / Bold Italic) name a ``font_weight`` + ``font_style`` PAIR. There
#:   is no control that moves the weight without the style, so the pair is
#:   one group. An unrecognised style name writes NEITHER (see
#:   :func:`parse_style_name`).
#: * ``all_caps`` and ``small_caps`` are two toggles whose mutual exclusion
#:   (CHARACTER.md: All Caps wins) can only be expressed by writing
#:   ``text_transform`` and ``font_variant`` together — turning All Caps ON
#:   must clear a small-caps ``font_variant``, which a one-attribute write
#:   cannot do. So both toggles own the same two-attribute CASE group.
#: * ``underline`` and ``strikethrough`` are two toggles feeding ONE CSS
#:   ``text-decoration`` token list. A token list cannot be written a token
#:   at a time, so any decoration edit re-derives the whole list from both
#:   flags — exactly as the dash family re-derives the whole dash pattern in
#:   the Stroke law.
#:
#: Three FIELDS also share the single-attribute BASELINE_SHIFT group:
#: ``superscript``, ``subscript`` and the numeric ``baseline_shift`` all
#: write the one ``baseline-shift`` attribute, with the toggles taking
#: precedence over the number (CHARACTER.md mutual exclusion). Many fields
#: to one group is not a wide group: the group is still one attribute.
#:
#: Notably NOT wide:
#:
#: * ``vertical_scale`` and ``horizontal_scale`` are SEPARATE groups. They
#:   are two independent inputs, so grouping them would let an edit of one
#:   stamp the panel's value for the other onto the element — the mistake
#:   the Stroke law's two arrowhead scales already paid for.
#: * ``font_size`` owns ONLY ``font_size``, never ``line_height``. Leading's
#:   Auto state is stored as an ABSENT ``line-height``, so preserving the
#:   attribute bit-for-bit keeps Auto alive and lets it re-derive against
#:   the new size. The whole-rebuild law needed a post-write hook to bump
#:   the panel's leading in step; the field-scoped law does not.
#:
#: The seven ``snap_*`` flags, ``touch_type_enabled``,
#: ``show_font_height_options`` and ``in_menu_font_previews`` are
#: deliberately absent: they are UI-only state (CHARACTER.md "Panel state"),
#: and toggling one must not push an undo step that changes nothing.
CHARACTER_EDIT_GROUPS: dict[str, str] = {
    "font_family": FONT_FAMILY,
    "style_name": STYLE,
    "font_size": FONT_SIZE,
    "leading": LEADING,
    "kerning": KERNING,
    "tracking": TRACKING,
    "vertical_scale": VERTICAL_SCALE,
    "horizontal_scale": HORIZONTAL_SCALE,
    "baseline_shift": BASELINE_SHIFT,
    "superscript": BASELINE_SHIFT,
    "subscript": BASELINE_SHIFT,
    "character_rotation": ROTATION,
    "all_caps": CASE,
    "small_caps": CASE,
    "underline": DECORATION,
    "strikethrough": DECORATION,
    "language": LANGUAGE,
    "anti_aliasing": AA_MODE,
    "no_break": NO_BREAK,
}


def character_edit_group(key: str) -> str | None:
    """The attribute group Character-panel field ``key`` owns, or ``None``
    when it owns none (so the edit writes nothing to the document)."""
    return CHARACTER_EDIT_GROUPS.get(key)


#: The groups fed by MORE THAN ONE panel field — derived from the table
#: above, never hand-listed. These are the only groups where "the edit names
#: its field" leaves anything open: the group's OTHER fields still have a say
#: in the attribute being written, and the law reads those from THE ELEMENT.
#:
#: THE SIBLING RULE. The committed field comes from panel state; every
#: sibling field of its group comes from the element being edited. Panel
#: state is NOT a picture of the selection — most Character controls display
#: panel-local state, and nothing in this law obliges the panel to have
#: mirrored the element before an edit lands. Reading a sibling from the
#: panel therefore destroys the element's attribute: with
#: ``text-decoration: line-through`` on the element and the panel's
#: strikethrough flag sitting at its ``False`` default, an Underline click
#: wrote a bare ``underline`` and the strikethrough was gone. (Only the Swift
#: port's panel VIEW pushed a mirror, which is why the two ports also
#: disagreed about what the same click meant — CHARPANEL repair, 2026-07-25.)
#:
#: Where the committed field and an element-read sibling CONFLICT, the
#: committed field wins: it is the one the user just chose. The single
#: exception is a numeric field at its identity — committing ``0`` into
#: Baseline Shift carries no intent, because ``0`` is exactly what that input
#: displays while super / sub is set, so the element's super / sub stands.
MULTI_FIELD_GROUPS: frozenset[str] = frozenset(
    g for g in CHARACTER_GROUP_ATTRS
    if sum(1 for v in CHARACTER_EDIT_GROUPS.values() if v == g) > 1
)


# ---------------------------------------------------------------------------
# The panel-field fallbacks
# ---------------------------------------------------------------------------

#: Character-panel field -> the value the law reads when the field is absent
#: from panel state. These are the panel defaults the workspace declares
#: (``workspace/panels/character.yaml`` ``state:``); the reference test
#: machine-checks this table against the generated bundle so a workspace
#: edit cannot silently drift from the law.
CHARACTER_PANEL_FIELDS: dict[str, Any] = {
    "font_family": "sans-serif",
    "style_name": "Regular",
    "font_size": 12.0,
    # `leading` is the one sentinel: None means "no committed leading",
    # which sends the LEADING group to the element's own Auto value.
    "leading": None,
    "kerning": "Auto",
    "tracking": 0.0,
    "vertical_scale": 100.0,
    "horizontal_scale": 100.0,
    "baseline_shift": 0.0,
    "character_rotation": 0.0,
    "all_caps": False,
    "small_caps": False,
    "superscript": False,
    "subscript": False,
    "underline": False,
    "strikethrough": False,
    "language": "en",
    "anti_aliasing": "Sharp",
    "no_break": False,
}


def _field(panel: dict[str, Any], key: str) -> Any:
    val = panel.get(key)
    return CHARACTER_PANEL_FIELDS.get(key) if val is None else val


def _num(panel: dict[str, Any], key: str) -> float:
    return float(_field(panel, key) or 0.0)


def _flag(panel: dict[str, Any], key: str) -> bool:
    return bool(_field(panel, key))


# ---------------------------------------------------------------------------
# The panel -> attribute conversions
# ---------------------------------------------------------------------------

def fmt_num(n: float) -> str:
    """A number formatted for a CSS length / value: integers carry no
    decimal point, fractions drop trailing zeros. Mirrors the Rust
    ``fmt_num`` and the Swift ``_fmtNum``."""
    if n == int(n):
        return str(int(n))
    s = f"{n:.4f}".rstrip("0").rstrip(".")
    return "0" if s == "-0" else s


def parse_style_name(name: str) -> tuple[str, str] | None:
    """``(font_weight, font_style)`` for a Style dropdown entry, or ``None``
    for an unrecognised name — which leaves BOTH attributes alone rather
    than guessing one."""
    return {
        "Regular": ("normal", "normal"),
        "Italic": ("normal", "italic"),
        "Bold": ("bold", "normal"),
        "Bold Italic": ("bold", "italic"),
        "Italic Bold": ("bold", "italic"),
    }.get(name.strip())


def text_decoration_from_flags(underline: bool, strikethrough: bool) -> str:
    """The CSS ``text-decoration`` token list for the two toggles, in
    alphabetical order so equality never depends on which toggle the user
    hit first."""
    parts = []
    if strikethrough:
        parts.append("line-through")
    if underline:
        parts.append("underline")
    return " ".join(parts)


def text_decoration_with_flags(
    existing: str, underline: bool, strikethrough: bool,
) -> str:
    """Update only ``underline`` and ``line-through`` in ``existing``, keeping
    any foreign tokens (e.g. ``overline``) in their original order."""
    parts = [
        tok for tok in str(existing or "").split()
        if tok not in ("none", "underline", "line-through")
    ]
    if strikethrough:
        parts.append("line-through")
    if underline:
        parts.append("underline")
    return " ".join(parts)


# ---------------------------------------------------------------------------
# The attribute -> flag inverses (the element side of the sibling rule)
# ---------------------------------------------------------------------------
#
# One per multi-field group. These are what make "the sibling comes from the
# element" executable: they read the element's attribute back into the panel
# flags that feed it. The ports mirror them (Rust `text_decoration_flags` /
# `case_flags` / `baseline_shift_state`, Swift the same names), and the panel
# DISPLAY mirror uses the same derivation — that is the point, there is one
# rule and it lives in the law.

def decoration_flags(text_decoration: str) -> tuple[bool, bool]:
    """``(underline, strikethrough)`` implied by a CSS ``text-decoration``
    token list. Order-insensitive; ``none`` and ``""`` both mean neither."""
    toks = str(text_decoration or "").split()
    return ("underline" in toks, "line-through" in toks)


def case_flags(text_transform: str, font_variant: str) -> tuple[bool, bool]:
    """``(all_caps, small_caps)`` implied by ``text-transform`` /
    ``font-variant``."""
    return (str(text_transform or "") == "uppercase",
            str(font_variant or "") == "small-caps")


def baseline_shift_state(baseline_shift: str) -> tuple[bool, bool, float]:
    """``(superscript, subscript, numeric_pt)`` implied by ``baseline-shift``.

    The three are mutually exclusive on the element: a ``super`` / ``sub``
    keyword carries no number, and a number carries neither keyword.
    """
    val = str(baseline_shift or "").strip()
    if val == "super":
        return (True, False, 0.0)
    if val == "sub":
        return (False, True, 0.0)
    return (False, False, parse_pt(val))


def _parse_pt_opt(s: str) -> float | None:
    val = str(s or "").strip()
    if not val:
        return None
    if val.endswith("pt"):
        val = val[:-2]
    try:
        return float(val)
    except ValueError:
        return None


def is_known_baseline_shift(baseline_shift: str) -> bool:
    """Whether ``baseline_shift`` is empty or a form the Character panel can
    read back (``baseline``, ``super``, ``sub``, or a pt/bare number)."""
    val = str(baseline_shift or "").strip()
    return val in ("", "baseline", "super", "sub") or _parse_pt_opt(val) is not None


def parse_pt(s: str) -> float:
    """``"4pt"`` / ``"4"`` -> 4.0; anything unparseable -> 0.0."""
    v = _parse_pt_opt(s)
    return 0.0 if v is None else v


def kerning_attr(raw: str) -> str:
    """The element's ``kerning`` attribute for a Kerning combo entry.

    Named modes pass through verbatim; a numeric entry is 1/1000 em and
    serialises to ``"{N}em"``. Empty / ``"0"`` / ``"Auto"`` all round-trip
    to an empty attribute, since Auto is the element default.
    """
    val = raw.strip()
    if val in ("", "0", "Auto"):
        return ""
    if val in ("Optical", "Metrics"):
        return val
    try:
        n = float(val)
    except ValueError:
        return ""
    if n == 0.0:
        return ""
    em = fmt_num(n / 1000.0)
    return "" if em == "0" else f"{em}em"


# ---------------------------------------------------------------------------
# The law
# ---------------------------------------------------------------------------

def character_with_field(
    base: dict[str, Any] | None, panel: dict[str, Any], field: str,
) -> dict[str, Any]:
    """``base`` with the group ``field`` owns overwritten, and every other
    attribute left exactly as it was.

    ``field`` is the panel field the user COMMITTED. It must own a group:
    callers check :func:`character_edit_group` first, because a field owning
    no group writes nothing at all — not even an undo step — and that is a
    decision about whether to touch the document, not about values. An
    unknown field here yields ``base`` unchanged.

    Only the committed field is read from ``panel``. Everything else comes
    from ``base``:

    * every attribute outside the group, trivially — that is field scoping;
    * the SIBLING fields of a multi-field group (:data:`MULTI_FIELD_GROUPS`),
      read back out of ``base``'s own attributes by the inverses above;
    * and the values a derivation needs from the element — notably the
      LEADING group's Auto test, which compares the panel's leading against
      the ELEMENT's ``font_size × 1.2`` rather than the panel's font size.
      The whole-rebuild law used the panel's, which was harmless only because
      it rewrote the size in the same breath; under the field-scoped law a
      leading edit must not consult a font-size field the user did not touch.
    """
    group = CHARACTER_EDIT_GROUPS.get(field)
    c = normalize_character(base)
    if group is None:
        return c
    if group == FONT_FAMILY:
        c["font_family"] = str(_field(panel, "font_family"))
    elif group == STYLE:
        parsed = parse_style_name(str(_field(panel, "style_name")))
        if parsed is not None:
            c["font_weight"], c["font_style"] = parsed
    elif group == FONT_SIZE:
        c["font_size"] = _num(panel, "font_size")
    elif group == LEADING:
        # Auto (an ABSENT line-height) is 120% of the element's font size.
        auto = c["font_size"] * 1.2
        leading = panel.get("leading")
        if leading is None or abs(float(leading) - auto) < 1e-6:
            c["line_height"] = ""
        else:
            c["line_height"] = f"{fmt_num(float(leading))}pt"
    elif group == KERNING:
        c["kerning"] = kerning_attr(str(_field(panel, "kerning")))
    elif group == TRACKING:
        tracking = _num(panel, "tracking")
        if tracking == 0.0:
            c["letter_spacing"] = ""
        else:
            em = fmt_num(tracking / 1000.0)
            c["letter_spacing"] = "" if em == "0" else f"{em}em"
    elif group == VERTICAL_SCALE:
        v = _num(panel, "vertical_scale")
        c["vertical_scale"] = "" if v == 100.0 else fmt_num(v)
    elif group == HORIZONTAL_SCALE:
        h = _num(panel, "horizontal_scale")
        c["horizontal_scale"] = "" if h == 100.0 else fmt_num(h)
    elif group == BASELINE_SHIFT:
        # THREE fields, one attribute: the two the user did not commit come
        # from the element. A toggle turned OFF therefore falls back to the
        # element's other keyword or its own numeric shift instead of wiping
        # the attribute with the panel's 0.
        orig_bs = c["baseline_shift"]
        foreign_bs = not is_known_baseline_shift(orig_bs)
        sup, sub, num = baseline_shift_state(orig_bs)
        if field == "superscript":
            sup = _flag(panel, "superscript")
            sub = False if sup else sub
        elif field == "subscript":
            sub = _flag(panel, "subscript")
            sup = False if sub else sup
        else:
            num = _num(panel, "baseline_shift")
            # An explicit shift replaces super / sub; a committed 0 does not,
            # because 0 is what the input displays while super / sub is set.
            if num != 0.0:
                sup = sub = False
        if sup:
            c["baseline_shift"] = "super"
        elif sub:
            c["baseline_shift"] = "sub"
        elif num != 0.0:
            c["baseline_shift"] = f"{fmt_num(num)}pt"
        elif foreign_bs:
            c["baseline_shift"] = orig_bs
        else:
            c["baseline_shift"] = ""
    elif group == ROTATION:
        rot = _num(panel, "character_rotation")
        c["rotate"] = "" if rot == 0.0 else fmt_num(rot)
    elif group == CASE:
        # The sibling toggle comes from the element, so turning one off
        # cannot clear the other's attribute; the committed toggle turned ON
        # still wins the exclusion.
        orig_tt = c["text_transform"]
        orig_fv = c["font_variant"]
        all_caps, small_caps = case_flags(orig_tt, orig_fv)
        if field == "all_caps":
            all_caps = _flag(panel, "all_caps")
        else:
            small_caps = _flag(panel, "small_caps")
            all_caps = False if small_caps else all_caps
        if all_caps:
            c["text_transform"] = "uppercase"
        elif orig_tt == "uppercase":
            c["text_transform"] = ""
        if small_caps and not all_caps:
            c["font_variant"] = "small-caps"
        elif orig_fv == "small-caps":
            c["font_variant"] = ""
    elif group == DECORATION:
        # One token list, two fields: the token the user did not commit is
        # read off the element, and foreign tokens (e.g. overline) stay in order.
        orig_td = c["text_decoration"]
        underline, strikethrough = decoration_flags(orig_td)
        if field == "underline":
            underline = _flag(panel, "underline")
        else:
            strikethrough = _flag(panel, "strikethrough")
        c["text_decoration"] = text_decoration_with_flags(
            orig_td, underline, strikethrough)
    elif group == LANGUAGE:
        c["xml_lang"] = str(_field(panel, "language"))
    elif group == AA_MODE:
        aa = str(_field(panel, "anti_aliasing"))
        c["aa_mode"] = "" if aa in ("Sharp", "") else aa
    elif group == NO_BREAK:
        c["no_break"] = _flag(panel, "no_break")
    return c


# ---------------------------------------------------------------------------
# The same law on a part of a text: a range, and the letter typed next
# ---------------------------------------------------------------------------
#
# A text is a list of PIECES. A piece is a flat map: its `content`, and the
# settings it holds of its own (:data:`PIECE_KEYS`); a setting it does not
# hold is the text's. The law above is asked once for each piece, with the
# piece's own settings laid over the text's for its base. So each piece
# supplies its own siblings, as each text of a selection does.

#: Character attribute -> the key a piece holds it under. The shift has a second
#: one, :data:`SCRIPT`.
PIECE_KEYS: dict[str, str] = {
    "font_family": "font_family",
    "font_size": "font_size",
    "font_weight": "font_weight",
    "font_style": "font_style",
    "text_decoration": "text_decoration",
    "text_transform": "text_transform",
    "font_variant": "font_variant",
    "baseline_shift": "baseline_shift",
    "line_height": "line_height",
    "letter_spacing": "letter_spacing",
    "xml_lang": "xml_lang",
    "aa_mode": "jas_aa_mode",
    "rotate": "rotate",
    "no_break": "jas_no_break",
    "kerning": "jas_kerning_mode",
    "horizontal_scale": "horizontal_scale",
    "vertical_scale": "vertical_scale",
}

#: ``super``, ``sub`` or ``none``: a piece with one stands by itself, whatever
#: shift the text has, and its ``baseline_shift`` counts from there.
SCRIPT = "jas_script"
_SCRIPTS = ("super", "sub", "none")

#: The two scales: a word of percent on a text, a number on a piece, 100 plain.
_SCALES = ("horizontal_scale", "vertical_scale")

#: The attributes a text holds as a word and a piece as a number, with the unit
#: the word ends in.
_PIECE_UNITS = {
    "baseline_shift": "pt", "line_height": "pt", "letter_spacing": "em",
    "rotate": "",
}


def attrs_over(
    base: dict[str, Any] | None, piece: dict[str, Any],
) -> dict[str, Any]:
    """The settings a piece is drawn with: its own, and the text's where it
    has none. The answer has the shape of a text's settings, so the law and
    the panel's display read it as they read a text."""
    out = normalize_character(base)
    for attr, key in PIECE_KEYS.items():
        own = piece.get(key)
        if attr == "baseline_shift" and piece.get(SCRIPT) in _SCRIPTS:
            own = own or 0.0
            if piece[SCRIPT] != "none":
                out[attr] = piece[SCRIPT]
                continue
        if own is None:
            continue
        if attr == "text_decoration":
            out[attr] = " ".join(own)
        elif attr in _SCALES:
            out[attr] = "" if fmt_num(own) == "100" else fmt_num(own)
        elif attr in _PIECE_UNITS:
            word = fmt_num(own)
            out[attr] = "" if word == "0" and attr != "line_height" else (
                word + _PIECE_UNITS[attr])
        else:
            out[attr] = own
    return out


def _group_on_a_piece(
    drawn: dict[str, Any], panel: dict[str, Any], field: str,
) -> dict[str, Any]:
    """What a press of ``field`` writes on a piece drawn with ``drawn``: the
    settings of its group, in a piece's own shape.

    A shift says both where the piece stands by itself and its number, so that
    what waits at a caret has the last word over the piece the letter joins. One
    the panel can not read (``30%``) stays as it is."""
    now = character_with_field(drawn, panel, field)
    out: dict[str, Any] = {}
    for attr in CHARACTER_GROUP_ATTRS.get(CHARACTER_EDIT_GROUPS.get(field), ()):
        key, word = PIECE_KEYS.get(attr), now[attr]
        if key is None:
            continue
        if attr == "text_decoration":
            out[key] = [t for t in word.split() if t != "none"]
        elif attr == "line_height" and word == "":
            out[key] = now["font_size"] * 1.2
        elif attr in _SCALES:
            out[key] = float(word or 100.0)
        elif attr == "baseline_shift" and word in ("super", "sub"):
            out.update({SCRIPT: word, key: 0.0})
        elif attr in _PIECE_UNITS:
            try:
                out[key] = float(word.removesuffix(_PIECE_UNITS[attr]) or 0.0)
            except ValueError:
                continue
            if attr == "baseline_shift":
                out[SCRIPT] = "none"
        else:
            out[key] = word
    return out


def without_the_texts_own(
    base: dict[str, Any] | None, piece: dict[str, Any],
) -> dict[str, Any]:
    """``piece`` with every setting left out that is the text's in any case."""
    text = normalize_character(base)
    script = piece.get(SCRIPT) if piece.get(SCRIPT) in _SCRIPTS else None
    same = {key for attr, key in PIECE_KEYS.items()
            if key in piece and not (script and attr == "baseline_shift")
            and _same_as_the_text(text, attr, piece[key])}
    out = {k: v for k, v in piece.items() if k not in same}
    if not script:
        return out
    # A piece that stands by itself says the same only where it would stand in
    # the same place at the same size without its script.
    own, word = out.pop("baseline_shift", 0.0), text["baseline_shift"]
    if script == "none":
        needless = word == "" or _same_as_the_text(text, "baseline_shift", own)
        if needless and word:
            own = 0.0
    else:
        needless = script == word and "font_size" not in out and not own
    if needless:
        del out[SCRIPT]
    return {**out, **({"baseline_shift": own} if own else {})}


def piece_with_field(
    base: dict[str, Any] | None, piece: dict[str, Any],
    panel: dict[str, Any], field: str,
) -> dict[str, Any]:
    """``piece`` after a press of ``field``: the group's settings by the law,
    every other one as it was."""
    return without_the_texts_own(base, {
        **piece, **_group_on_a_piece(attrs_over(base, piece), panel, field)})


def _same_as_the_text(text: dict[str, Any], attr: str, own: Any) -> bool:
    if attr == "no_break":
        return not own  # no text has it, so a piece says it or nothing
    word = text[attr]
    if attr == "kerning":
        return ("" if own == "Auto" else own) == ("" if word == "Auto" else word)
    if attr in _SCALES:
        said = _number_opt(word) if word else 100.0
        return said is not None and abs(own - said) < 1e-6
    if attr == "text_decoration":
        return sorted(own) == sorted(t for t in word.split() if t != "none")
    if attr == "line_height" and word == "":
        return abs(own - text["font_size"] * 1.2) < 1e-6
    if attr in _PIECE_UNITS:
        try:
            return abs(own - float(word.removesuffix(_PIECE_UNITS[attr]) or 0.0)) < 1e-6
        except ValueError:
            return False
    return own == word


def joined_pieces(pieces: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """Neighbours that hold the same settings are one piece."""
    out: list[dict[str, Any]] = []
    for p in pieces:
        own = {k: v for k, v in p.items() if k != "content"}
        if out and own == {k: v for k, v in out[-1].items() if k != "content"}:
            out[-1]["content"] += p["content"]
        elif p["content"]:
            out.append(dict(p))
    return out


def range_with_field(
    base: dict[str, Any] | None, pieces: list[dict[str, Any]],
    lo: int, hi: int, panel: dict[str, Any], field: str,
) -> list[dict[str, Any]]:
    """The pieces after a press of ``field`` on the letters ``lo`` to ``hi``.
    Each piece inside keeps what it has of its own and takes the press; a
    field that owns no attribute changes nothing."""
    attrs = CHARACTER_GROUP_ATTRS.get(CHARACTER_EDIT_GROUPS.get(field), ())
    if not any(a in PIECE_KEYS for a in attrs):
        return pieces
    out, at = [], 0
    for p in pieces:
        text = p["content"]
        a, b = (min(max(x - at, 0), len(text)) for x in (lo, hi))
        out.append({**p, "content": text[:a]})
        out.append(piece_with_field(
            base, {**p, "content": text[a:b]}, panel, field))
        out.append({**p, "content": text[b:]})
        at += len(text)
    return joined_pieces(out)


#: The attributes of a letter about which the panel says nothing: what Reset
#: Panel gives back. The law's own plain element.
PLAIN_PIECE: dict[str, Any] = {
    "font_family": "sans-serif", "font_size": 12.0, "font_weight": "normal",
    "font_style": "normal", "text_decoration": [], "text_transform": "",
    "font_variant": "", "baseline_shift": 0.0, "line_height": 12.0 * 1.2,
    "letter_spacing": 0.0, "xml_lang": "", "jas_aa_mode": "", "rotate": 0.0,
    "jas_no_break": False, SCRIPT: "none", "jas_kerning_mode": "",
    "horizontal_scale": 100.0, "vertical_scale": 100.0,
}


def text_with_field(
    base: dict[str, Any] | None, pieces: list[dict[str, Any]],
    panel: dict[str, Any], field: str,
) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    """A whole text after a press of ``field``: its attributes by the law, and
    its pieces as they were, but for No Break, which only the pieces hold."""
    if CHARACTER_EDIT_GROUPS.get(field) == NO_BREAK:
        n = sum(len(p["content"]) for p in pieces)
        return normalize_character(base), range_with_field(
            base, pieces, 0, n, panel, field)
    return character_with_field(base, panel, field), pieces


def text_reset(
    base: dict[str, Any] | None, pieces: list[dict[str, Any]],
) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    """Reset Panel on a whole text: plain attributes, and pieces that hold
    nothing of what the panel writes. A decoration ``none`` stays: it says the
    same as the empty one."""
    mine = {*PIECE_KEYS.values(), SCRIPT}
    plain = dict(CHARACTER_DEFAULTS)
    if (base or {}).get("text_decoration") == "none":
        plain["text_decoration"] = "none"
    return plain, joined_pieces(
        [{k: v for k, v in p.items() if k not in mine} for p in pieces])


def range_reset(
    base: dict[str, Any] | None, pieces: list[dict[str, Any]], lo: int, hi: int,
) -> list[dict[str, Any]]:
    """Reset Panel on the letters ``lo`` to ``hi``: the plain values, written
    where the text says something else."""
    out, at = [], 0
    for p in pieces:
        text = p["content"]
        a, b = (min(max(x - at, 0), len(text)) for x in (lo, hi))
        out.append({**p, "content": text[:a]})
        out.append(without_the_texts_own(
            base, {**p, **PLAIN_PIECE, "content": text[a:b]}))
        out.append({**p, "content": text[b:]})
        at += len(text)
    return joined_pieces(out)


def every_letter_held(pieces: list[dict[str, Any]]) -> bool:
    """Whether all letters have No Break: what a whole text shows of it."""
    held = [bool(p.get("jas_no_break")) for p in pieces if p["content"]]
    return bool(held) and all(held)


def piece_a_letter_joins(
    pieces: list[dict[str, Any]], at: int,
) -> dict[str, Any]:
    """The piece a letter typed at ``at`` becomes part of: between two pieces,
    the one before the caret."""
    for p in pieces:
        if at <= len(p["content"]):
            return p
        at -= len(p["content"])
    return {}


def letter_with_field(
    base: dict[str, Any] | None, pieces: list[dict[str, Any]], at: int,
    waiting: dict[str, Any], panel: dict[str, Any], field: str,
) -> dict[str, Any]:
    """What waits for the next letter after a press of ``field`` at a caret.
    ``waiting`` is what earlier presses left; this one adds its group to it.
    The document is not touched. The answer names a setting even where it is
    the text's, for the letter may join a piece that has another."""
    lands = attrs_over(base, piece_a_letter_joins(pieces, at))
    return {**waiting,
            **_group_on_a_piece(attrs_over(lands, waiting), panel, field)}


# ---------------------------------------------------------------------------
# What the panel shows
# ---------------------------------------------------------------------------

def shown_values(attrs: dict[str, Any] | None) -> dict[str, Any]:
    """The panel's fields for letters drawn with ``attrs``, in the panel's
    units: every field that owns an attribute. The inverse of the law."""
    a = normalize_character(attrs)
    size = a["font_size"]
    underline, strikethrough = decoration_flags(a["text_decoration"])
    all_caps, small_caps = case_flags(a["text_transform"], a["font_variant"])
    superscript, subscript, shift = baseline_shift_state(a["baseline_shift"])
    leading = _parse_pt_opt(a["line_height"])
    weight = a["font_weight"]
    bold = weight == "bold" or (weight.isdecimal() and int(weight) >= 600)
    italic = a["font_style"] in ("italic", "oblique")
    kerning = a["kerning"]
    if kerning not in ("", "Auto", "Optical", "Metrics"):
        em = _number_opt(kerning.strip().removesuffix("em"))
        kerning = kerning if em is None else fmt_num(em * 1000.0)
    return {
        "font_family": a["font_family"],
        "style_name": {(True, True): "Bold Italic", (True, False): "Bold",
                       (False, True): "Italic"}.get((bold, italic), "Regular"),
        "font_size": size,
        "leading": size * 1.2 if leading is None else leading,
        "kerning": kerning or "Auto",
        "tracking": _number_or(
            a["letter_spacing"].strip().removesuffix("em"), 0.0) * 1000.0,
        "vertical_scale": _number_or(a["vertical_scale"], 100.0),
        "horizontal_scale": _number_or(a["horizontal_scale"], 100.0),
        "baseline_shift": shift,
        "character_rotation": _number_or(a["rotate"], 0.0),
        "all_caps": all_caps,
        "small_caps": small_caps,
        "superscript": superscript,
        "subscript": subscript,
        "underline": underline,
        "strikethrough": strikethrough,
        "language": a["xml_lang"],
        "anti_aliasing": a["aa_mode"] or "Sharp",
        "no_break": bool(a["no_break"]),
    }


def _number_opt(word: str) -> float | None:
    try:
        return float(word)
    except ValueError:
        return None


def _number_or(word: str, otherwise: float) -> float:
    n = _number_opt(word)
    return otherwise if n is None else n


def shown_on_range(
    base: dict[str, Any] | None, pieces: list[dict[str, Any]], lo: int, hi: int,
) -> dict[str, Any]:
    """What the panel shows of the letters ``lo`` to ``hi``: a field what all
    of them share, else ``None``, a blank field; a button on only if every
    letter has it. Pieces are compared as SHOWN, so a weight of 700 and a
    ``bold`` agree."""
    out: dict[str, Any] | None = None
    at = 0
    for p in pieces:
        start, at = at, at + len(p["content"])
        if max(lo, start) >= min(hi, at):
            continue
        own = shown_values(attrs_over(base, p))
        out = own if out is None else _shared(out, own)
    return shown_values(base) if out is None else out


def shown_of_texts(texts: list[dict[str, Any]]) -> dict[str, Any]:
    """What the panel shows of whole texts, each given by its attributes: a
    field what all of them share, as :func:`shown_on_range` has it for pieces.
    Empty with no text: the panel's own values stand."""
    out: dict[str, Any] = {}
    for n, text in enumerate(texts):
        own = shown_values(text)
        out = _shared(out, own) if n else own
    return out


def _shared(a: dict[str, Any], b: dict[str, Any]) -> dict[str, Any]:
    return {k: v if v == b[k] else (False if isinstance(b[k], bool) else None)
            for k, v in a.items()}


def shown_at_caret(
    base: dict[str, Any] | None, pieces: list[dict[str, Any]], at: int,
    waiting: dict[str, Any],
) -> dict[str, Any]:
    """What the panel shows at a caret: what a letter typed there gets."""
    lands = attrs_over(base, piece_a_letter_joins(pieces, at))
    return shown_values(attrs_over(lands, waiting))
