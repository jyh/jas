"""Word-wrapped text layout with per-character hit testing.

Pure layout: takes a `measure(s) -> float` callable that returns the pixel
width of a string and produces glyphs and lines. The closure can be backed
by Qt's `QFontMetricsF.horizontalAdvance` in production and a deterministic
stub in tests.

For point text (`max_width <= 0`) wrapping is disabled; only hard `\\n`
splits lines. For area text wrapping breaks on whitespace runs. A word
longer than `max_width` is broken at character boundaries. All character
indices are *Python str indices* (which are also code-point indices).
"""

from __future__ import annotations

from dataclasses import dataclass, field
from collections.abc import Callable
import unicodedata


@dataclass
class Glyph:
    idx: int
    line: int
    x: float
    right: float
    baseline_y: float
    top: float
    height: float
    is_trailing_space: bool = False


@dataclass
class LineInfo:
    start: int
    end: int
    hard_break: bool
    top: float
    baseline_y: float
    height: float
    width: float
    # Index range into `TextLayout.glyphs` for this line. Filled in at
    # the end of `layout()` so cursor/hit_test can slice in O(line)
    # rather than filtering the whole glyph list.
    glyph_start: int = 0
    glyph_end: int = 0
    # True when the line was wrapped at a hyphenation breakpoint
    # inside a word — the renderer must append a visible hyphen
    # glyph at the line's end. The synthetic hyphen advance is
    # already baked into the line's last visible glyph's `right`.
    trailing_hyphen: bool = False


@dataclass
class TextLayout:
    glyphs: list[Glyph] = field(default_factory=list)
    lines: list[LineInfo] = field(default_factory=list)
    font_size: float = 0.0
    char_count: int = 0
    cluster_ends: list[int] = field(default_factory=list)

    def cursor_xy(self, cursor: int) -> tuple[float, float, float]:
        cursor = min(cursor, self.char_count)
        line_no = self.line_for_cursor(cursor)
        line = self.lines[line_no]
        height = line.height
        baseline_y = line.baseline_y
        line_glyphs = self.glyphs[line.glyph_start:line.glyph_end]
        if cursor == line.start:
            return (0.0, baseline_y, height)
        if cursor >= line.end:
            x = line_glyphs[-1].right if line_glyphs else 0.0
            return (x, baseline_y, height)
        for g in line_glyphs:
            if g.idx == cursor:
                return (g.x, baseline_y, height)
        return (0.0, baseline_y, height)

    def line_for_cursor(self, cursor: int) -> int:
        for i, l in enumerate(self.lines):
            if cursor < l.end:
                return i
            if cursor == l.end:
                if l.hard_break:
                    return i
                if i == len(self.lines) - 1:
                    return i
                return i + 1
        return len(self.lines) - 1

    def _cluster_hit_on_line(self, glyphs_on_line: list[Glyph], target_x: float) -> int | None:
        ce = self.cluster_ends
        ci = 0
        gi = 0
        n_g = len(glyphs_on_line)
        while gi < n_g:
            g_first = glyphs_on_line[gi]
            if ce:
                while ci < len(ce) and ce[ci] <= g_first.idx:
                    ci += 1
                c_end = ce[ci] if ci < len(ce) else g_first.idx + 1
            else:
                c_end = g_first.idx + 1
            gj = gi + 1
            while gj < n_g and glyphs_on_line[gj].idx < c_end:
                gj += 1
            g_last = glyphs_on_line[gj - 1]
            mid = (g_first.x + g_last.right) / 2.0
            if target_x < mid:
                return g_first.idx
            gi = gj
        return None

    def hit_test(self, x: float, y: float) -> int:
        if not self.lines:
            return 0
        line_no = len(self.lines) - 1
        for i, l in enumerate(self.lines):
            if y < l.top + l.height:
                line_no = i
                break
        line = self.lines[line_no]
        glyphs_on_line = [g for g in self.glyphs[line.glyph_start:line.glyph_end]
                          if not g.is_trailing_space]
        if not glyphs_on_line:
            return line.start
        if x <= glyphs_on_line[0].x:
            return line.start
        hit = self._cluster_hit_on_line(glyphs_on_line, x)
        if hit is not None:
            return hit
        last_visible = glyphs_on_line[-1].idx + 1
        if line.hard_break:
            return line.end
        return max(line.start, min(last_visible, line.end))

    def cursor_up(self, cursor: int) -> int:
        line_no = self.line_for_cursor(cursor)
        if line_no == 0:
            return 0
        x, _, _ = self.cursor_xy(cursor)
        return self._cursor_at_line_x(line_no - 1, x)

    def cursor_down(self, cursor: int) -> int:
        line_no = self.line_for_cursor(cursor)
        if line_no + 1 >= len(self.lines):
            return self.char_count
        x, _, _ = self.cursor_xy(cursor)
        return self._cursor_at_line_x(line_no + 1, x)

    def _cursor_at_line_x(self, line_no: int, target_x: float) -> int:
        line = self.lines[line_no]
        glyphs_on_line = [g for g in self.glyphs[line.glyph_start:line.glyph_end]
                          if not g.is_trailing_space]
        if not glyphs_on_line:
            return line.start
        if target_x <= glyphs_on_line[0].x:
            return line.start
        hit = self._cluster_hit_on_line(glyphs_on_line, target_x)
        if hit is not None:
            return hit
        return line.end


@dataclass
class HyphenOpts:
    """Hyphenation options for greedy (non-justify) layout. When
    passed to :func:`layout_with_hyphen`, the layout will try to
    break long words at hyphenation candidates instead of wrapping
    the whole word to the next line. Mirrors Rust ``HyphenOpts``."""
    min_word: int = 6
    min_before: int = 2
    min_after: int = 2
    # When False, words starting with an uppercase letter are
    # excluded from hyphenation (proper-noun protection).
    allow_capitalized: bool = False


# Unicode 16/17 Canonical_Combining_Class == 9 (Virama) scalars, shared across
# Python, Rust, and Swift so Indic/Sinhala virama-joining matches regardless of
# host unicodedata version.
_VIRAMA_SCALARS = frozenset((
    0x094D, 0x09CD, 0x0A4D, 0x0ACD, 0x0B4D, 0x0BCD, 0x0C4D, 0x0CCD, 0x0D3B, 0x0D3C,
    0x0D4D, 0x0DCA, 0x0E3A, 0x0EBA, 0x0F84, 0x1039, 0x103A, 0x1714, 0x1715, 0x1734,
    0x17D2, 0x1A60, 0x1B44, 0x1BAA, 0x1BAB, 0x1BF2, 0x1BF3, 0x2D7F, 0xA806, 0xA82C,
    0xA8C4, 0xA953, 0xA9C0, 0xAAF6, 0xABED, 0x10A3F, 0x11046, 0x11070, 0x1107F, 0x110B9,
    0x11133, 0x11134, 0x111C0, 0x11235, 0x112EA, 0x1134D, 0x113CE, 0x113CF, 0x113D0, 0x11442,
    0x114C2, 0x115BF, 0x1163F, 0x116B6, 0x1172B, 0x11839, 0x1193D, 0x1193E, 0x119E0, 0x11A34,
    0x11A47, 0x11A99, 0x11C3F, 0x11D44, 0x11D45, 0x11D97, 0x11F41, 0x11F42, 0x1612F,
))


def is_virama(ch: str) -> bool:
    """Whether ``ch`` has Unicode Canonical Combining Class 9 (Virama)."""
    cp = ord(ch)
    return cp in _VIRAMA_SCALARS or unicodedata.combining(ch) == 9


# The Gurmukhi letters that have a form below the letter before them.
_GURMUKHI_BELOW = frozenset("ਗਚਟਠਤਥਦਨਮਯਰਵਹ")

# Signs of class 9 that never make one sign of two letters: the Thai and Lao dots,
# the Tibetan halanta and the Myanmar asat.
_NEVER_JOINS = frozenset("\u0e3a\u0eba\u0f84\u103a")


def _script_joins(first: str, second: str) -> bool:
    """Whether the script lets two clusters be one sign: the first ends in a virama
    (a joiner after it aside) and the two are such a pair. A face's kerning after a
    virama is no join, and widths alone cannot tell the two apart."""
    letter = first.rstrip("\u200d")
    if not letter or not second or not is_virama(letter[-1]):
        return False
    sign, before = letter[-1], letter[-2:-1]
    if sign == "\u0bcd":  # Tamil: ksha, and shri with either letter
        return (before == "க" and second[0] == "ஷ") or (before in ("ஸ", "ஶ") and second.startswith("ரீ"))
    if sign == "\u0dca":  # Sinhala: only with a joiner
        return first != letter
    if sign == "\u0a4d":
        return second[0] in _GURMUKHI_BELOW
    return sign not in _NEVER_JOINS


def _face_joins(first: str, second: str, of: Callable[[str], float]) -> bool:
    """Whether the face makes one sign of a pair that its script lets join: together
    they are not as wide as the two apart, by a share of them, so at any size."""
    apart = of(first) + of(second)
    return abs(of(first + second) - apart) > 0.001 * apart


def _shaped_letters_memo(
    text: str, of: Callable[[str], float]
) -> list[tuple[int, str]]:
    ends = grapheme_end_indices(text)
    if not ends:
        return []
    starts = [0, *(e + 1 for e in ends[:-1])]
    uax = [(s, text[s:e + 1]) for s, e in zip(starts, ends)]
    if not any(is_virama(ch) for ch in text):
        return uax
    out: list[tuple[int, str]] = []
    for s, c in uax:
        if out and _script_joins(out[-1][1], c) and _face_joins(out[-1][1], c, of):
            out[-1] = (out[-1][0], out[-1][1] + c)
        else:
            out.append((s, c))
    return out


def shaped_letters(
    text: str, measure: Callable[[str], float]
) -> list[tuple[int, str]]:
    """Return ``(start_scalar_idx, cluster)`` pieces of ``text`` as shaped by
    ``measure``: UAX #29 extended grapheme clusters with adjacent clusters
    joined when the script lets them join (``_script_joins``) and the face
    does (``_face_joins``).
    Font-independent caret boundaries (``grapheme_end_indices``) do not follow
    this rule."""
    said: dict[str, float] = {}

    def of(s: str) -> float:
        if s not in said:
            said[s] = measure(s)
        return said[s]

    return _shaped_letters_memo(text, of)


def letter_widths(text: str, measure: Callable[[str], float]) -> list[float]:
    """How much a line grows by each shaped letter (UAX #29 cluster, plus
    face-joined virama conjuncts) of ``text``: a piece with the one after it,
    less that one alone, as a face sets some pairs closer and some as one sign
    (TYPE_TOOL.md, "Where the lines and the caret are"). The last piece, and
    one before a line break, is as wide as it is alone. Each piece's width
    stands on its first Unicode scalar and ``0.0`` on the rest, so that no line
    is broken inside one."""
    if not text:
        return []
    said: dict[str, float] = {}

    def of(s: str) -> float:
        if s not in said:
            said[s] = measure(s)
        return said[s]

    clusters = [c for _, c in _shaped_letters_memo(text, of)]
    if not clusters:
        return []
    out: list[float] = []
    for i, a in enumerate(clusters):
        b = clusters[i + 1] if i + 1 < len(clusters) else ""
        if a in ("\n", "\r\n") or b in ("", "\n", "\r\n"):
            w = of(a)
        else:
            w = of(a + b) - of(b)
        out.append(w)
        if len(a) > 1:
            out.extend([0.0] * (len(a) - 1))
    return out


# The classes of Unicode 17 (UAX #29) that `unicodedata` does not give, as the Rust app's
# library has them. A sign that joins two consonants into one stack:
_INCB_LINKERS = frozenset((
    0x094D, 0x09CD, 0x0ACD, 0x0B4D, 0x0C4D, 0x0D4D, 0x1039, 0x17D2, 0x1A60, 0x1B44, 0x1BAB,
    0xA9C0, 0xAAF6, 0x10A3F, 0x11133, 0x113D0, 0x1193E, 0x11A47, 0x11A99, 0x11F42,
))

# A consonant that can stand in one:
_INCB_CONSONANT_RANGES = (
    (0x0915, 0x0939), (0x0958, 0x095F),
    (0x0995, 0x09A8), (0x09AA, 0x09B0), (0x09B2, 0x09B2), (0x09B6, 0x09B9),
    (0x09DC, 0x09DD), (0x09DF, 0x09DF), (0x09F0, 0x09F1),
    (0x0A95, 0x0AA8), (0x0AAA, 0x0AB0), (0x0AB2, 0x0AB3), (0x0AB5, 0x0AB9), (0x0AF9, 0x0AF9),
    (0x0B15, 0x0B28), (0x0B2A, 0x0B30), (0x0B32, 0x0B33), (0x0B35, 0x0B39),
    (0x0B5C, 0x0B5D), (0x0B5F, 0x0B5F), (0x0B71, 0x0B71),
    (0x0C15, 0x0C28), (0x0C2A, 0x0C39), (0x0C58, 0x0C5A),
    (0x0D15, 0x0D3A),
    (0x0978, 0x097F), (0x1000, 0x102A), (0x103F, 0x103F), (0x1050, 0x1055), (0x105A, 0x105D),
    (0x1061, 0x1061), (0x1065, 0x1066), (0x106E, 0x1070), (0x1075, 0x1081), (0x108E, 0x108E),
    (0x1780, 0x17B3), (0x1A20, 0x1A54), (0x1B0B, 0x1B0C), (0x1B13, 0x1B33), (0x1B45, 0x1B4C),
    (0x1B83, 0x1BA0), (0x1BAE, 0x1BAF), (0x1BBB, 0x1BBD), (0xA989, 0xA98B), (0xA98F, 0xA9B2),
    (0xA9E0, 0xA9E4), (0xA9E7, 0xA9EF), (0xA9FA, 0xA9FE), (0xAA60, 0xAA6F), (0xAA71, 0xAA73),
    (0xAA7A, 0xAA7A), (0xAA7E, 0xAA7F), (0xAAE0, 0xAAEA), (0xABC0, 0xABDA), (0x10A00, 0x10A00),
    (0x10A10, 0x10A13), (0x10A15, 0x10A17), (0x10A19, 0x10A35), (0x11103, 0x11126), (0x11144, 0x11144),
    (0x11147, 0x11147), (0x11380, 0x11389), (0x1138B, 0x1138B), (0x1138E, 0x1138E), (0x11390, 0x113B5),
    (0x11900, 0x11906), (0x11909, 0x11909), (0x1190C, 0x11913), (0x11915, 0x11916), (0x11918, 0x1192F),
    (0x11A00, 0x11A00), (0x11A0B, 0x11A32), (0x11A50, 0x11A50), (0x11A5C, 0x11A83), (0x11F04, 0x11F10),
    (0x11F12, 0x11F33),
)

# A mark by its category that is a letter of its own all the same (Myanmar's tall vowels):
_NOT_SPACING_MARK_RANGES = (
    (0x102B, 0x102C), (0x1038, 0x1038), (0x1062, 0x1064), (0x1067, 0x106D), (0x1083, 0x1083),
    (0x1087, 0x108C), (0x108F, 0x108F), (0x109A, 0x109C), (0x1A61, 0x1A61), (0x1A63, 0x1A64),
    (0xAA7B, 0xAA7B), (0xAA7D, 0xAA7D), (0x11720, 0x11721),
)

# A sign that carries on the letter before it, and is no `Mn` or `Me`:
_EXTEND_RANGES = (
    (0x200C, 0x200C), (0xFE00, 0xFE0F), (0xE0020, 0xE007F), (0xE0100, 0xE01EF), (0x1F3FB, 0x1F3FF),
    (0x09BE, 0x09BE), (0x09D7, 0x09D7), (0x0B3E, 0x0B3E), (0x0B57, 0x0B57), (0x0BBE, 0x0BBE),
    (0x0BD7, 0x0BD7), (0x0CC0, 0x0CC0), (0x0CC2, 0x0CC2), (0x0CC7, 0x0CC8), (0x0CCA, 0x0CCB),
    (0x0CD5, 0x0CD6), (0x0D3E, 0x0D3E), (0x0D57, 0x0D57), (0x0DCF, 0x0DCF), (0x0DDF, 0x0DDF),
    (0x1715, 0x1715), (0x1734, 0x1734), (0x1B35, 0x1B35), (0x1B3B, 0x1B3B), (0x1B3D, 0x1B3D),
    (0x1B43, 0x1B44), (0x1BAA, 0x1BAA), (0x1BF2, 0x1BF3), (0x302E, 0x302F), (0xA953, 0xA953),
    (0xA9C0, 0xA9C0), (0xFF9E, 0xFF9F), (0x111C0, 0x111C0), (0x11235, 0x11235), (0x1133E, 0x1133E),
    (0x1134D, 0x1134D), (0x11357, 0x11357), (0x114B0, 0x114B0), (0x114BD, 0x114BD), (0x115AF, 0x115AF),
    (0x116B6, 0x116B6), (0x11930, 0x11930), (0x1193D, 0x1193D), (0x11F41, 0x11F41), (0x16FF0, 0x16FF1),
    (0x1D165, 0x1D166), (0x1D16D, 0x1D172),
)

# A sign that stands before its letter and is part of it (the number signs of Arabic):
_PREPEND_RANGES = (
    (0x0600, 0x0605), (0x06DD, 0x06DD), (0x070F, 0x070F), (0x0890, 0x0891), (0x08E2, 0x08E2),
    (0x0D4E, 0x0D4E), (0x110BD, 0x110BD), (0x110CD, 0x110CD), (0x111C2, 0x111C3), (0x113D1, 0x113D1),
    (0x1193F, 0x1193F), (0x11941, 0x11941), (0x11A84, 0x11A89), (0x11D46, 0x11D46), (0x11F02, 0x11F02),
)


def _within(cp: int, ranges: tuple[tuple[int, int], ...]) -> bool:
    return any(lo <= cp <= hi for lo, hi in ranges)


def _is_incb_consonant(cp: int) -> bool:
    return cp >= 0x0915 and _within(cp, _INCB_CONSONANT_RANGES)


def _is_ext_pict(ch: str, cp: int, cat: str) -> bool:
    if 0x1F000 <= cp <= 0x1FAFF:
        return not 0x1F1E6 <= cp <= 0x1F1FF and not 0x1F3FB <= cp <= 0x1F3FF
    if cat == "So" and (0x2300 <= cp <= 0x27BF or 0x2B00 <= cp <= 0x2BFF):
        return True
    if _within(cp, ((0x2194, 0x2199), (0x21A9, 0x21AA), (0x25FB, 0x25FE), (0x2934, 0x2935))):
        return True  # arrows and squares, signs of mathematics by their category
    return cp in (0x00A9, 0x00AE, 0x203C, 0x2049, 0x2122, 0x2139, 0x3030, 0x303D, 0x3297, 0x3299)


def _gcb_kind(ch: str) -> str:
    cp = ord(ch)
    if cp == 0x000D:
        return "CR"
    if cp == 0x000A:
        return "LF"
    if cp == 0x200D:
        return "ZWJ"
    if 0x1F1E6 <= cp <= 0x1F1FF:
        return "RI"
    if (0x1100 <= cp <= 0x115F) or (0xA960 <= cp <= 0xA97C):
        return "L"
    if (0x1160 <= cp <= 0x11A7) or (0xD7B0 <= cp <= 0xD7C6):
        return "V"
    if (0x11A8 <= cp <= 0x11FF) or (0xD7CB <= cp <= 0xD7FB):
        return "T"
    if 0xAC00 <= cp <= 0xD7A3:
        return "LV" if (cp - 0xAC00) % 28 == 0 else "LVT"
    if _within(cp, _PREPEND_RANGES):
        return "Prepend"
    if cp in (0x0E33, 0x0EB3):  # the `am` of Thai and Lao: a letter by its category
        return "SpacingMark"
    cat = unicodedata.category(ch)
    if cat in ("Mn", "Me") or _within(cp, _EXTEND_RANGES):
        return "Extend"
    if cat == "Mc":
        return "Other" if _within(cp, _NOT_SPACING_MARK_RANGES) else "SpacingMark"
    if cat in ("Cc", "Zl", "Zp", "Cf"):
        return "Control"
    return "Other"


def grapheme_end_indices(text: str) -> list[int]:
    """Return the index of the last Unicode scalar of each extended grapheme
    cluster (UAX #29, including GB9c Indic Conjunct Break and GB11 ZWJ emoji)."""
    n = len(text)
    if n == 0:
        return []
    ends: list[int] = []
    # Track state across cluster for GB9c (Indic), GB11 (ExtPict ZWJ), GB12/13 (RI).
    # incb_state: 0=none, 1=after Consonant(+Extend*), 2=after Consonant+...+Linker(+Extend*)
    # pict_state: 0=none, 1=after ExtPict(+Extend*), 2=after ExtPict+Extend*+ZWJ
    prev_kind = ""
    incb_state = 0
    pict_state = 0
    ri_odd = False

    for i, ch in enumerate(text):
        cp = ord(ch)
        cat = unicodedata.category(ch)
        kind = _gcb_kind(ch)
        is_pict = _is_ext_pict(ch, cp, cat)
        is_cons = _is_incb_consonant(cp)
        is_linker = cp in _INCB_LINKERS
        is_incb_ext = kind in ("Extend", "ZWJ") and not is_linker and cp != 0x200C

        if i > 0:
            join = False
            if prev_kind == "CR" and kind == "LF":
                join = True  # GB3
            elif prev_kind in ("Control", "CR", "LF") or kind in ("Control", "CR", "LF"):
                join = False  # GB4 / GB5
            elif (
                (prev_kind == "L" and kind in ("L", "V", "LV", "LVT"))
                or (prev_kind in ("LV", "V") and kind in ("V", "T"))
                or (prev_kind in ("LVT", "T") and kind == "T")
            ):
                join = True  # GB6 / GB7 / GB8
            elif kind in ("Extend", "ZWJ", "SpacingMark"):
                join = True  # GB9 / GB9a
            elif prev_kind == "Prepend":
                join = True  # GB9b
            elif incb_state == 2 and is_cons:
                join = True  # GB9c
            elif pict_state == 2 and is_pict:
                join = True  # GB11
            elif prev_kind == "RI" and kind == "RI" and ri_odd:
                join = True  # GB12 / GB13

            if not join:
                ends.append(i - 1)
                incb_state = 0
                pict_state = 0
                ri_odd = False

        # Update state machines for current scalar.
        if is_cons:
            incb_state = 1
        elif incb_state >= 1 and is_linker:
            incb_state = 2
        elif incb_state >= 1 and is_incb_ext:
            pass
        else:
            incb_state = 0

        if is_pict:
            pict_state = 1
        elif pict_state == 1 and kind == "Extend":
            pass
        elif pict_state == 1 and kind == "ZWJ":
            pict_state = 2
        else:
            pict_state = 0

        if kind == "RI":
            ri_odd = not ri_odd
        else:
            ri_odd = False

        prev_kind = kind

    ends.append(n - 1)
    return ends


def _is_no_letter_spacing_char(ch: str) -> bool:
    cp = ord(ch)
    return (
        cp == 0x00AD
        or cp == 0x034F
        or cp == 0x061C
        or 0x115F <= cp <= 0x1160
        or 0x17B4 <= cp <= 0x17B5
        or cp == 0x180E
        or 0x200B <= cp <= 0x200F
        or 0x202A <= cp <= 0x202E
        or 0x2060 <= cp <= 0x206F
        or cp == 0x3164
        or 0xFE00 <= cp <= 0xFE0F
        or cp in (0xFEFF, 0xFFA0, 0xFFFC)
    )


def _is_joined_script_char(ch: str) -> bool:
    """Row 701 (b) & row 739: the 7 cursive/joined scripts whose letter-spacing
    Chrome 159 suppresses (Arabic, Syriac, N'Ko, Mandaic, Mongolian, Phags-pa,
    Hanifi Rohingya), including their digits, script-specific punctuation,
    Syriac U+1DFA, reversed punctuation (U+204F, U+2E41), Coptic epact digits
    (U+102E1..102FB), and Rumi numerals (U+10E60..10E7E), excluding Inherited
    combining marks (U+064B..0655, U+0670) and Common format marks (U+0605,
    U+06DD, U+08E2) which Chrome spaces when standalone."""
    cp = ord(ch)
    return (
        0x0600 <= cp <= 0x0604
        or 0x0606 <= cp <= 0x064A
        or 0x0656 <= cp <= 0x066F
        or 0x0671 <= cp <= 0x06DC
        or 0x06DE <= cp <= 0x06FF
        or 0x0700 <= cp <= 0x077F
        or 0x07C0 <= cp <= 0x07FF
        or 0x0840 <= cp <= 0x08E1
        or 0x08E3 <= cp <= 0x08FF
        or 0x1800 <= cp <= 0x18AF
        or cp == 0x1DFA
        or cp == 0x204F
        or cp == 0x2E41
        or 0xA840 <= cp <= 0xA87F
        or 0xFB50 <= cp <= 0xFDCF
        or 0xFDF0 <= cp <= 0xFDFF
        or 0xFE70 <= cp <= 0xFEFC
        or 0x102E1 <= cp <= 0x102FB
        or 0x10D00 <= cp <= 0x10D3F
        or 0x10E60 <= cp <= 0x10E7E
        or 0x10EC0 <= cp <= 0x10EFF
        or 0x11660 <= cp <= 0x1167F
        or 0x1EE00 <= cp <= 0x1EEFF
    )


def cluster_gets_letter_spacing(cluster: str) -> bool:
    """Whether an extended grapheme cluster receives CSS letter-spacing:
    False when every scalar in the cluster is an invisible format character
    (row 709 / row 739), when the cluster starts with a joiner (ZWNJ/ZWJ) with
    optional combining marks, or when the cluster's base belongs to one of
    Chrome 159's seven cursive/joined scripts (row 701 (b) / row 739)."""
    if not cluster or all(_is_no_letter_spacing_char(c) for c in cluster):
        return False
    first = cluster[0]
    if first in ("\u200c", "\u200d"):
        return False
    return not _is_joined_script_char(first)


def add_grapheme_spacing(
    text: str,
    widths: list[float],
    spacing: float,
    measure: Callable[[str], float] | None = None,
) -> list[float]:
    """Add ``spacing`` once per visible shaped letter (UAX #29 extended
    grapheme cluster, plus face-joined virama conjuncts when ``measure`` is
    supplied), on the last Unicode scalar of each letter, matching Chrome's CSS
    ``letter-spacing`` and CoreText's ``.kern``. Clusters made solely of
    invisible format characters receive no spacing. When ``spacing == 0.0``,
    returns ``widths`` unchanged (bit-for-bit identical)."""
    if spacing == 0.0:
        return widths
    out = list(widths)
    n = len(out)
    if measure is not None:
        for start, cluster in shaped_letters(text, measure):
            idx = start + len(cluster) - 1
            if idx < n and cluster_gets_letter_spacing(cluster):
                out[idx] += spacing
        return out
    start = 0
    for idx in grapheme_end_indices(text):
        if idx < n and cluster_gets_letter_spacing(text[start:idx + 1]):
            out[idx] += spacing
        start = idx + 1
    return out


def shaped_spacing_after_runs(
    runs: list[tuple[str, Callable[[str], float]]],
    spacing: float,
) -> list[float]:
    """Per-scalar letter-spacing across multiple styled runs: begin with every
    visible letter's end of the WHOLE text (``add_grapheme_spacing``), and take
    away only the ends that stand strictly inside a face-joined virama piece of
    a range. A range's own boundaries are never asked for, so a flag cut after
    its first half keeps every spacing."""
    whole = "".join(t for t, _ in runs)
    out = add_grapheme_spacing(whole, [0.0] * len(whole), spacing)
    if spacing == 0.0 or not whole or not any(is_virama(ch) for ch in whole):
        return out
    offset = 0
    for text, measure in runs:
        if any(is_virama(ch) for ch in text):
            for local_start, cluster in shaped_letters(text, measure):
                p_start = offset + local_start
                p_end = p_start + len(cluster)
                for idx in range(p_start, p_end - 1):
                    out[idx] = 0.0
        offset += len(text)
    return out


def layout(content: str, max_width: float, font_size: float,
           measure: Callable[[str], float],
           first_line_extra: float = 0.0,
           per_char_widths: list[float] | None = None) -> TextLayout:
    return _layout_inner(content, max_width, font_size, None, measure,
                         first_line_extra, per_char_widths)


def layout_with_hyphen(content: str, max_width: float, font_size: float,
                        opts: HyphenOpts,
                        measure: Callable[[str], float],
                        first_line_extra: float = 0.0,
                        per_char_widths: list[float] | None = None) -> TextLayout:
    """Variant of :func:`layout` that consults hyphenation patterns
    when a non-whitespace token doesn't fit on the current line.
    Used by :func:`layout_with_paragraphs` for non-justify segments
    where ``seg.hyphenate`` is set. Mirrors Rust
    ``layout_with_hyphen``."""
    return _layout_inner(content, max_width, font_size, opts, measure,
                         first_line_extra, per_char_widths)


def _layout_inner(content: str, max_width: float, font_size: float,
                   hyph_opts: HyphenOpts | None,
                   measure: Callable[[str], float],
                   first_line_extra: float = 0.0,
                   per_char_widths: list[float] | None = None) -> TextLayout:
    line_height = font_size
    ascent = font_size * 0.8
    glyphs: list[Glyph] = []
    lines: list[LineInfo] = []
    chars = list(content)
    widths = (
        per_char_widths
        if per_char_widths is not None and len(per_char_widths) == len(chars)
        else letter_widths(content, measure)
    )
    n = len(chars)
    idx = 0
    line_no = 0
    line_start_char = 0
    x = 0.0

    # First line is shifted right by ``first_line_extra`` (positive
    # for indent, the negative-hanging case is handled by the segment
    # caller). To keep the line from running past the right edge we
    # narrow the wrap width for that line only.
    def _line_max(ln: int) -> float:
        if max_width <= 0.0:
            return max_width
        if ln == 0 and first_line_extra > 0.0:
            return max(0.0, max_width - first_line_extra)
        return max_width

    def push_line(start: int, end: int, hard_break: bool, line_width: float,
                   trailing_hyphen: bool = False) -> None:
        top = line_no * line_height
        lines.append(LineInfo(
            start=start, end=end, hard_break=hard_break,
            top=top, baseline_y=top + ascent,
            height=line_height, width=line_width,
            trailing_hyphen=trailing_hyphen,
        ))

    while idx < n:
        if chars[idx] == '\n':
            push_line(line_start_char, idx, True, x)
            line_no += 1
            line_start_char = idx + 1
            x = 0.0
            idx += 1
            continue
        is_ws = chars[idx].isspace()
        end = idx + 1
        while end < n and chars[end] != '\n' and chars[end].isspace() == is_ws:
            end += 1
        token = ''.join(chars[idx:end])
        token_w = sum(widths[idx:end])

        if is_ws:
            for k in range(len(token)):
                cw = widths[idx + k]
                glyphs.append(Glyph(
                    idx=idx + k, line=line_no, x=x, right=x + cw,
                    baseline_y=line_no * line_height + ascent,
                    top=line_no * line_height, height=line_height,
                ))
                x += cw
            idx = end
            continue

        if max_width > 0.0 and x + token_w > _line_max(line_no) and x > 0.0:
            # Hyphenation: try to split the token at a hyphenation
            # breakpoint that fits on the current line. Picks the
            # *largest* prefix that still leaves room for the hyphen,
            # greedy-style. If no break fits, falls through to the
            # standard wrap below. Mirrors Rust ``layout_inner``
            # hyphenation branch.
            hyphen_split: tuple[int, float] | None = None
            if hyph_opts is not None:
                token_chars = list(token)
                starts_capital = (len(token_chars) > 0
                                   and token_chars[0].isupper())
                allowed = (len(token_chars) >= hyph_opts.min_word
                           and (hyph_opts.allow_capitalized
                                or not starts_capital))
                if allowed:
                    from algorithms.hyphenator import (
                        EN_US_PATTERNS_SAMPLE as _EN, hyphenate as _hyph,
                    )
                    breaks = _hyph(token, _EN,
                                    hyph_opts.min_before,
                                    hyph_opts.min_after)
                    hyphen_w = measure("-")
                    avail = _line_max(line_no) - x
                    # Try the largest valid break point first.
                    for bi in range(len(token_chars) - 1, 0, -1):
                        if not (bi < len(breaks) and breaks[bi]):
                            continue
                        prefix_w = sum(widths[idx:idx + bi])
                        if prefix_w + hyphen_w <= avail:
                            hyphen_split = (bi, prefix_w)
                            break

            if hyphen_split is not None:
                split_at, _prefix_w = hyphen_split
                token_chars = list(token)
                # Emit the prefix glyphs on the current line, then the
                # synthetic hyphen, then wrap.
                for k in range(split_at):
                    cw = widths[idx + k]
                    glyphs.append(Glyph(
                        idx=idx + k, line=line_no, x=x, right=x + cw,
                        baseline_y=line_no * line_height + ascent,
                        top=line_no * line_height, height=line_height,
                    ))
                    x += cw
                hyphen_w = measure("-")
                # Synthetic hyphen glyph carries idx = split_at break
                # point so hit-test still maps to a real char. The
                # renderer recognises trailing_hyphen on the line and
                # draws the visible '-' here.
                glyphs.append(Glyph(
                    idx=idx + split_at, line=line_no,
                    x=x, right=x + hyphen_w,
                    baseline_y=line_no * line_height + ascent,
                    top=line_no * line_height, height=line_height,
                ))
                line_w = x + hyphen_w
                push_line(line_start_char, idx + split_at, False, line_w,
                           trailing_hyphen=True)
                line_no += 1
                line_start_char = idx + split_at
                x = 0.0
                # Place the tail token starting at x=0.
                tail_chars = token_chars[split_at:]
                tail_w = sum(widths[idx + split_at:end])
                if max_width > 0.0 and tail_w > _line_max(line_no):
                    # Char-by-char break.
                    for k in range(len(tail_chars)):
                        cw = widths[idx + split_at + k]
                        if x + cw > _line_max(line_no) and x > 0.0:
                            push_line(line_start_char, idx + split_at + k,
                                       False, x)
                            line_no += 1
                            line_start_char = idx + split_at + k
                            x = 0.0
                        glyphs.append(Glyph(
                            idx=idx + split_at + k, line=line_no,
                            x=x, right=x + cw,
                            baseline_y=line_no * line_height + ascent,
                            top=line_no * line_height, height=line_height,
                        ))
                        x += cw
                else:
                    cur_x = x
                    for k in range(len(tail_chars)):
                        cw = widths[idx + split_at + k]
                        glyphs.append(Glyph(
                            idx=idx + split_at + k, line=line_no,
                            x=cur_x, right=cur_x + cw,
                            baseline_y=line_no * line_height + ascent,
                            top=line_no * line_height, height=line_height,
                        ))
                        cur_x += cw
                    x = cur_x
                idx = end
                continue

            # No hyphenation break fits — fall through to standard
            # wrap-before-token path.
            for g in reversed(glyphs):
                if g.line != line_no:
                    break
                if not chars[g.idx].isspace():
                    break
                g.is_trailing_space = True
            push_line(line_start_char, idx, False, x)
            line_no += 1
            line_start_char = idx
            x = 0.0

        if max_width > 0.0 and token_w > _line_max(line_no) and x == 0.0:
            for k in range(len(token)):
                cw = widths[idx + k]
                if x + cw > _line_max(line_no) and x > 0.0:
                    push_line(line_start_char, idx + k, False, x)
                    line_no += 1
                    line_start_char = idx + k
                    x = 0.0
                glyphs.append(Glyph(
                    idx=idx + k, line=line_no, x=x, right=x + cw,
                    baseline_y=line_no * line_height + ascent,
                    top=line_no * line_height, height=line_height,
                ))
                x += cw
        else:
            cur_x = x
            for k in range(len(token)):
                cw = widths[idx + k]
                glyphs.append(Glyph(
                    idx=idx + k, line=line_no, x=cur_x, right=cur_x + cw,
                    baseline_y=line_no * line_height + ascent,
                    top=line_no * line_height, height=line_height,
                ))
                cur_x += cw
            x = cur_x

        idx = end

    push_line(line_start_char, n, False, x)
    if not lines:
        push_line(0, 0, False, 0.0)

    # Fill glyph_start/glyph_end for each line by sweeping the glyph
    # list once. Glyphs are emitted in line order.
    gi = 0
    for li, line in enumerate(lines):
        line.glyph_start = gi
        while gi < len(glyphs) and glyphs[gi].line == li:
            gi += 1
        line.glyph_end = gi

    return TextLayout(
        glyphs=glyphs,
        lines=lines,
        font_size=font_size,
        char_count=n,
        cluster_ends=[e + 1 for e in grapheme_end_indices(content)],
    )


def ordered_range(a: int, b: int) -> tuple[int, int]:
    return (a, b) if a <= b else (b, a)


# ── Phase 5 paragraph-aware layout ──────────────────────────

from enum import Enum


class TextAlign(Enum):
    """Horizontal alignment within a paragraph's effective box (the
    box width minus left/right indents). Phase 10 lights up
    ``JUSTIFY`` for area text via the every-line composer; point
    text and text-on-path coerce ``justify`` back to ``LEFT``."""
    LEFT = "left"
    CENTER = "center"
    RIGHT = "right"
    JUSTIFY = "justify"


@dataclass
class ParagraphSegment:
    """Per-paragraph layout constraints derived from the wrapper
    tspan attributes (or panel defaults when there is no wrapper).
    All indent / space values are in pixels."""
    char_start: int = 0
    char_end: int = 0
    left_indent: float = 0.0
    right_indent: float = 0.0
    # text-indent — additional x offset on the *first* line only.
    # Signed; negative produces a hanging indent. Phase 5 supports
    # non-negative values; negative falls back to 0. Ignored when
    # ``list_style`` is non-None per PARAGRAPH.md §Marker rendering.
    first_line_indent: float = 0.0
    # jas:space-before — extra vertical gap above this paragraph.
    # Always 0 for the first paragraph in the element.
    space_before: float = 0.0
    space_after: float = 0.0
    text_align: TextAlign = TextAlign.LEFT
    # jas:list-style — Phase 6. When non-None, the paragraph is a
    # list item: the layout pushes every line by an extra
    # ``marker_gap`` (so the marker has room before the text) and
    # ignores ``first_line_indent``. The marker glyph itself is
    # drawn at ``x = left_indent`` by the renderer.
    list_style: str | None = None
    # Gap between marker and text. Phase 6 uses a fixed 12pt per
    # PARAGRAPH.md §Marker rendering.
    marker_gap: float = 0.0
    # jas:hanging-punctuation — Phase 7. When True, hangable chars
    # at line start / end offset outside the effective edge by their
    # own advance width per PARAGRAPH.md §Hanging Punctuation.
    # Alignment interaction: left-aligned hangs only left side,
    # right-aligned only right, centered both.
    hanging_punctuation: bool = False
    # ── Phase 10: Justification dialog soft constraints ──
    word_spacing_min: float = 80.0
    word_spacing_desired: float = 100.0
    word_spacing_max: float = 133.0
    last_line_align: "TextAlign" = TextAlign.LEFT
    # ── Phase 10: Hyphenation dialog wiring ──
    hyphenate: bool = False
    # Defaults match Illustrator / InDesign Hyphenation dialog:
    # 6 / 2 / 2. The previous 3 / 1 / 1 was loose enough that the
    # sample pattern set produced "T-rump" (matching ".un1" / "1ru"
    # patterns at min_before=1).
    hyphenate_min_word: int = 6
    hyphenate_min_before: int = 2
    hyphenate_min_after: int = 2
    # 0 (Better Spacing) ... 6 (Fewer Hyphens)
    hyphenate_bias: int = 0
    # ``jas:hyphenate-capitalized`` — when False (the default in
    # Illustrator / InDesign / Word), proper nouns and other words
    # starting with an uppercase letter are NOT broken at
    # hyphenation candidates. Avoids breaks like "T-rump".
    hyphenate_capitalized: bool = False


def _trimmed_line_width(line: LineInfo, glyphs: list[Glyph]) -> float:
    """Visible width of a line: max ``right`` of any non-trailing-
    whitespace glyph, or 0 when the line has none."""
    w = 0.0
    for g in glyphs[line.glyph_start:line.glyph_end]:
        if not g.is_trailing_space and g.right > w:
            w = g.right
    return w


def layout_with_paragraphs(
    content: str,
    max_width: float,
    font_size: float,
    paragraphs: list[ParagraphSegment],
    measure: Callable[[str], float],
    per_char_widths: list[float] | None = None,
) -> TextLayout:
    """Paragraph-aware layout. For each segment lays out the covered
    slice with the segment's effective wrap width
    (``max_width - left_indent - right_indent``), inserts
    ``space_before`` / ``space_after`` vertical gaps between
    paragraphs (the very first paragraph's ``space_before`` is
    always skipped per PARAGRAPH.md §SVG attribute mapping), shifts
    the first line by ``first_line_indent``, and applies the
    segment's horizontal alignment.

    ``paragraphs`` must be ordered by ``char_start``; gaps and
    content past the last segment fall back to a default paragraph.
    When empty the entire content is one default paragraph —
    equivalent to calling :func:`layout`.

    Phase 5: alignment supports ``LEFT`` / ``CENTER`` / ``RIGHT``.
    The four ``JUSTIFY_*`` modes fall back to ``LEFT``."""
    chars = list(content)
    n = len(chars)
    line_height = font_size
    ascent = font_size * 0.8

    # Build the effective segment list: gap-fill so every char is
    # covered exactly once.
    segs: list[ParagraphSegment] = []
    cursor = 0
    for p in paragraphs:
        s = min(max(p.char_start, cursor), n)
        e = min(max(p.char_end, s), n)
        if s > cursor:
            segs.append(ParagraphSegment(char_start=cursor, char_end=s))
        if e > s:
            seg = ParagraphSegment(
                char_start=s, char_end=e,
                left_indent=p.left_indent, right_indent=p.right_indent,
                first_line_indent=p.first_line_indent,
                space_before=p.space_before, space_after=p.space_after,
                text_align=p.text_align,
                list_style=p.list_style, marker_gap=p.marker_gap,
                hanging_punctuation=p.hanging_punctuation,
                word_spacing_min=p.word_spacing_min,
                word_spacing_desired=p.word_spacing_desired,
                word_spacing_max=p.word_spacing_max,
                last_line_align=p.last_line_align,
                hyphenate=p.hyphenate,
                hyphenate_min_word=p.hyphenate_min_word,
                hyphenate_min_before=p.hyphenate_min_before,
                hyphenate_min_after=p.hyphenate_min_after,
                hyphenate_bias=p.hyphenate_bias,
                hyphenate_capitalized=p.hyphenate_capitalized)
            segs.append(seg)
        cursor = e
    if cursor < n:
        segs.append(ParagraphSegment(char_start=cursor, char_end=n))
    if not segs:
        if paragraphs:
            p = paragraphs[0]
            segs.append(ParagraphSegment(
                char_start=0, char_end=n,
                left_indent=p.left_indent, right_indent=p.right_indent,
                first_line_indent=p.first_line_indent,
                space_before=p.space_before, space_after=p.space_after,
                text_align=p.text_align,
                list_style=p.list_style, marker_gap=p.marker_gap,
                hanging_punctuation=p.hanging_punctuation,
                word_spacing_min=p.word_spacing_min,
                word_spacing_desired=p.word_spacing_desired,
                word_spacing_max=p.word_spacing_max,
                last_line_align=p.last_line_align,
                hyphenate=p.hyphenate,
                hyphenate_min_word=p.hyphenate_min_word,
                hyphenate_min_before=p.hyphenate_min_before,
                hyphenate_min_after=p.hyphenate_min_after,
                hyphenate_bias=p.hyphenate_bias,
                hyphenate_capitalized=p.hyphenate_capitalized))
        else:
            segs.append(ParagraphSegment(char_start=0, char_end=n))

    all_glyphs: list[Glyph] = []
    all_lines: list[LineInfo] = []
    y_offset = 0.0
    line_count = 0

    for pi, seg in enumerate(segs):
        if pi > 0:
            y_offset += seg.space_before
        slice_str = ''.join(chars[seg.char_start:seg.char_end])
        seg_widths = (
            per_char_widths[seg.char_start:seg.char_end]
            if per_char_widths is not None and len(per_char_widths) == n
            else None
        )
        # Phase 6: an active list adds marker_gap to the effective
        # left indent (so the marker has room before the text) AND
        # suppresses first_line_indent — the marker already occupies
        # the first-line position so a separate first-line offset
        # would push the text away from the marker.
        has_list = seg.list_style is not None
        list_indent = seg.marker_gap if has_list else 0.0
        effective_max = max(
            0.0, max_width - seg.left_indent - list_indent - seg.right_indent
        ) if max_width > 0.0 else 0.0
        # Negative first_line_indent (hanging indent) shifts the
        # first line LEFT of the left-indent edge — keep the sign so
        # the per-line offset can hang. Pulling the first line into
        # negative x relies on the segment's left_indent being large
        # enough to hold it; clipping is a UI concern handled outside
        # the layout. Mirrors OCaml text_layout.ml.
        first_line_extra = 0.0 if has_list else seg.first_line_indent
        # Phase 10: justify segments go through the every-line composer
        # instead of greedy first-fit. Falls back to greedy when the
        # composer can't find a feasible composition.
        para: TextLayout
        if seg.text_align == TextAlign.JUSTIFY and effective_max > 0.0:
            kp_para = _justify_layout_segment(slice_str, effective_max,
                                                font_size, seg, measure,
                                                first_line_extra)
            para = kp_para if kp_para is not None else layout(
                slice_str, effective_max, font_size, measure,
                first_line_extra, seg_widths)
        elif seg.hyphenate and effective_max > 0.0:
            # Non-justify segment with hyphenate enabled: greedy
            # layout with the hyphenation-aware breakpoint search.
            opts = HyphenOpts(
                min_word=seg.hyphenate_min_word,
                min_before=seg.hyphenate_min_before,
                min_after=seg.hyphenate_min_after,
                allow_capitalized=getattr(seg, "hyphenate_capitalized", False))
            para = layout_with_hyphen(slice_str, effective_max,
                                       font_size, opts, measure,
                                       first_line_extra, seg_widths)
        else:
            para = layout(slice_str, effective_max, font_size, measure,
                          first_line_extra, seg_widths)
        first_line_no_in_combined = line_count
        # A segment may span multiple sub-paragraphs (the user typed
        # "a\nb\nc" then applied panel attrs — one wrapper covers all
        # three). space_before / space_after are paragraph attributes,
        # so they must apply between each sub-paragraph too, not just
        # between top-level segments. Accumulates as we cross hard
        # breaks within the segment.
        sub_para_delta = 0.0
        for li, line in enumerate(para.lines):
            if li > 0 and para.lines[li - 1].hard_break:
                sub_para_delta += seg.space_after + seg.space_before
            x_shift = seg.left_indent + list_indent \
                + (first_line_extra if li == 0 else 0.0)
            line_avail = max(0.0, effective_max - (first_line_extra if li == 0 else 0.0)) \
                if effective_max > 0.0 else 0.0
            visible_w = _trimmed_line_width(line, para.glyphs)
            # Phase 7: hanging punctuation. Offset hangable chars at
            # line start / end outside the effective edge per
            # PARAGRAPH.md §Hanging Punctuation. Alignment per spec:
            # left-aligned hangs only left, right-aligned only right,
            # centered both.
            left_hang_w = 0.0
            right_hang_w = 0.0
            if seg.hanging_punctuation:
                # Justify is treated like Left/Center for left-edge
                # hangs. A stretched line has been made as much wider as
                # hangs at its two sides (`_justify_layout_segment`), so moving it
                # to the left lets the right side hang too.
                allow_left = seg.text_align in (
                    TextAlign.LEFT, TextAlign.CENTER, TextAlign.JUSTIFY)
                allow_right = seg.text_align in (TextAlign.RIGHT, TextAlign.CENTER)
                line_glyphs = para.glyphs[line.glyph_start:line.glyph_end]
                first_g = next((g for g in line_glyphs if not g.is_trailing_space), None)
                last_g = next((g for g in reversed(line_glyphs) if not g.is_trailing_space), None)
                if allow_left and first_g is not None:
                    c = chars[seg.char_start + first_g.idx]
                    if is_left_hanger(c):
                        left_hang_w = first_g.right - first_g.x
                if allow_right and last_g is not None:
                    c = chars[seg.char_start + last_g.idx]
                    if is_right_hanger(c):
                        right_hang_w = last_g.right - last_g.x
            effective_visible_w = max(0.0, visible_w - left_hang_w - right_hang_w)
            # For a justified segment the body lines are stretched to
            # fill the line width by the composer, so a Justify-arm
            # shift of 0 leaves them flush with both edges. The LAST
            # line of each sub-paragraph (line ending in '\n', plus
            # the segment's overall final line) is *not* stretched, so
            # it needs to be positioned per ``seg.last_line_align``.
            # Without the hard_break check the last visible line of
            # the first sub-paragraph stays left-aligned even when the
            # user picked Justify Center / Right.
            is_last_line_of_segment = (li + 1 == len(para.lines))
            is_last_line_of_subparagraph = line.hard_break
            if (seg.text_align == TextAlign.JUSTIFY
                    and (is_last_line_of_segment
                         or is_last_line_of_subparagraph)):
                effective_align = seg.last_line_align
            else:
                effective_align = seg.text_align
            if effective_align == TextAlign.CENTER:
                align_shift = (line_avail - effective_visible_w) / 2.0 - left_hang_w \
                    if line_avail > effective_visible_w else -left_hang_w
            elif effective_align == TextAlign.RIGHT:
                align_shift = line_avail - effective_visible_w \
                    if line_avail > effective_visible_w else 0.0
            else:
                # LEFT or JUSTIFY: ragged left edge (or justify-already-
                # applied-by-composer to fill the box).
                align_shift = -left_hang_w
            total_shift = x_shift + align_shift
            orig_start = seg.char_start + line.start
            orig_end = seg.char_start + line.end
            top = y_offset + line.top + sub_para_delta
            baseline = y_offset + line.baseline_y + sub_para_delta
            glyph_start = len(all_glyphs)
            for g in para.glyphs[line.glyph_start:line.glyph_end]:
                all_glyphs.append(Glyph(
                    idx=seg.char_start + g.idx,
                    line=first_line_no_in_combined + li,
                    x=g.x + total_shift,
                    right=g.right + total_shift,
                    baseline_y=g.baseline_y + y_offset + sub_para_delta,
                    top=g.top + y_offset + sub_para_delta,
                    height=g.height,
                    is_trailing_space=g.is_trailing_space))
            glyph_end = len(all_glyphs)
            all_lines.append(LineInfo(
                start=orig_start, end=orig_end,
                hard_break=line.hard_break,
                top=top, baseline_y=baseline,
                height=line.height,
                width=visible_w + total_shift,
                glyph_start=glyph_start, glyph_end=glyph_end,
                trailing_hyphen=line.trailing_hyphen))
            line_count += 1
        if para.lines:
            y_offset += len(para.lines) * line_height + sub_para_delta
        y_offset += seg.space_after

    if not all_lines:
        # Empty content — keep single-empty-line invariant.
        all_lines.append(LineInfo(
            start=0, end=0, hard_break=False,
            top=0.0, baseline_y=ascent, height=line_height, width=0.0))

    return TextLayout(
        glyphs=all_glyphs,
        lines=all_lines,
        font_size=font_size,
        char_count=n,
        cluster_ends=[e + 1 for e in grapheme_end_indices(content)],
    )


def build_paragraph_segments(
    tspans: tuple,  # tuple[Tspan, ...] — avoid circular import
    content: str,
    is_area: bool,
    shown: list[str] | None = None,
) -> list[ParagraphSegment]:
    """Build [ParagraphSegment] list from a Text/TextPath's tspans.
    Each tspan whose ``jas_role == "paragraph"`` is a wrapper that
    opens a new segment. Returns ``[]`` when no wrapper is present
    (caller falls back to default-paragraph layout)."""
    total_chars = len(content)
    segs: list[ParagraphSegment] = []
    cursor = 0
    current: ParagraphSegment | None = None
    for ti, t in enumerate(tspans):
        body_chars = len(shown[ti]) if shown is not None and ti < len(shown) else len(t.content)
        if t.jas_role == "paragraph":
            if current is not None:
                current.char_end = cursor
                if current.char_end > current.char_start:
                    segs.append(current)
            list_style = t.jas_list_style
            marker_gap = MARKER_GAP_PT if list_style is not None else 0.0
            ta = _text_align_from(t.text_align, is_area)
            lla = _last_line_align_from(t.text_align_last, ta, is_area)
            _ws_min = t.jas_word_spacing_min if t.jas_word_spacing_min is not None else 80.0
            _ws_des = t.jas_word_spacing_desired if t.jas_word_spacing_desired is not None else 100.0
            _ws_max = t.jas_word_spacing_max if t.jas_word_spacing_max is not None else 133.0
            # Sanity-clamp: jas_word_spacing_desired out of [min,max] is
            # invalid data and would produce 0-width or negative glue,
            # squashing words together. Snap into range.
            if _ws_des < _ws_min:
                _ws_des = _ws_min
            if _ws_des > _ws_max:
                _ws_des = _ws_max
            current = ParagraphSegment(
                char_start=cursor, char_end=cursor,
                left_indent=t.jas_left_indent or 0.0,
                right_indent=t.jas_right_indent or 0.0,
                first_line_indent=t.text_indent or 0.0,
                space_before=t.jas_space_before or 0.0,
                space_after=t.jas_space_after or 0.0,
                text_align=ta,
                list_style=list_style, marker_gap=marker_gap,
                hanging_punctuation=bool(t.jas_hanging_punctuation),
                word_spacing_min=_ws_min,
                word_spacing_desired=_ws_des,
                word_spacing_max=_ws_max,
                last_line_align=lla,
                hyphenate=bool(t.jas_hyphenate),
                # Defaults match Illustrator / InDesign Hyphenation
                # dialog: 6 / 2 / 2 (was 3 / 1 / 1, which broke
                # "T-rump" via the sample pattern set).
                hyphenate_min_word=int(t.jas_hyphenate_min_word) if t.jas_hyphenate_min_word is not None else 6,
                hyphenate_min_before=int(t.jas_hyphenate_min_before) if t.jas_hyphenate_min_before is not None else 2,
                hyphenate_min_after=int(t.jas_hyphenate_min_after) if t.jas_hyphenate_min_after is not None else 2,
                hyphenate_bias=int(t.jas_hyphenate_bias) if t.jas_hyphenate_bias is not None else 0,
                # Capitalized words (proper nouns) excluded from
                # hyphenation by default per Illustrator / InDesign /
                # Word convention.
                hyphenate_capitalized=bool(t.jas_hyphenate_capitalized) if t.jas_hyphenate_capitalized is not None else False)
        else:
            cursor += body_chars
    if current is not None:
        current.char_end = min(cursor, total_chars)
        if current.char_end > current.char_start or (not segs and total_chars == 0):
            segs.append(current)
    return segs


def _text_align_from(value: str | None, is_area: bool) -> TextAlign:
    """Map the wrapper tspan's ``text-align`` string to a TextAlign.
    Phase 10 promotes ``justify`` to ``JUSTIFY`` for area text;
    point text and text-on-path coerce ``justify`` back to LEFT."""
    if value == "center":
        return TextAlign.CENTER
    if value == "right":
        return TextAlign.RIGHT
    if value == "justify" and is_area:
        return TextAlign.JUSTIFY
    return TextAlign.LEFT


def _last_line_align_from(value: str | None, base: TextAlign,
                           is_area: bool) -> TextAlign:
    """Map the wrapper tspan's ``text-align-last`` string to the
    last-line alignment of a justified paragraph. Ignored when the
    paragraph isn't justified."""
    if base != TextAlign.JUSTIFY or not is_area:
        return TextAlign.LEFT
    if value == "center":
        return TextAlign.CENTER
    if value == "right":
        return TextAlign.RIGHT
    if value == "justify":
        return TextAlign.JUSTIFY
    return TextAlign.LEFT


# ── Phase 7: hanging punctuation char-class predicates ──────

# Open-side hangers: straight quotes (both sides), left curly /
# angle quotes, open brackets.
_LEFT_HANGERS = frozenset({
    '"', "'",
    "\u201C", "\u2018",      # left curly double / single quote
    "\u00AB", "\u2039",      # left angle double / single
    "(", "[", "{",
})

# Close-side hangers: straight quotes, right curly / angle quotes,
# close brackets, period / comma, hyphen / en dash / em dash. Dashes
# only ever hang at end-of-line — the layout consults this on the
# last visible glyph so that constraint is implicit.
_RIGHT_HANGERS = frozenset({
    '"', "'",
    "\u201D", "\u2019",      # right curly double / single quote
    "\u00BB", "\u203A",      # right angle double / single
    ")", "]", "}",
    ".", ",",
    "-", "\u2013", "\u2014",
})


def is_left_hanger(c: str) -> bool:
    """True if ``c`` may hang into the left margin per
    PARAGRAPH.md §Hanging Punctuation."""
    return c in _LEFT_HANGERS


def is_right_hanger(c: str) -> bool:
    """True if ``c`` may hang into the right margin per
    PARAGRAPH.md §Hanging Punctuation."""
    return c in _RIGHT_HANGERS


# ── Phase 6: list markers + counter run rule ────────────────

MARKER_GAP_PT: float = 12.0
"""Gap between marker and text per PARAGRAPH.md §Marker rendering."""


def to_alpha(n: int, upper: bool) -> str:
    """1 → 'a', 26 → 'z', 27 → 'aa', 28 → 'ab', ... Spreadsheet-
    style base-26 with no zero digit. ``upper`` capitalises."""
    if n <= 0:
        return ""
    base = ord("A") if upper else ord("a")
    chars = []
    v = n
    while v > 0:
        v -= 1
        chars.append(chr(base + (v % 26)))
        v //= 26
    return "".join(reversed(chars))


def to_roman(n: int, upper: bool) -> str:
    """1 → 'i', 4 → 'iv', 9 → 'ix', 1990 → 'mcmxc'. Above 3999
    falls back to ``(N)`` since standard Roman tops out at MMMCMXCIX."""
    if n <= 0:
        return ""
    if n > 3999:
        return f"({n})"
    pairs = [
        (1000, "M", "m"), (900, "CM", "cm"),
        (500, "D", "d"),  (400, "CD", "cd"),
        (100, "C", "c"),  (90, "XC", "xc"),
        (50, "L", "l"),   (40, "XL", "xl"),
        (10, "X", "x"),   (9, "IX", "ix"),
        (5, "V", "v"),    (4, "IV", "iv"),
        (1, "I", "i"),
    ]
    out = []
    v = n
    for val, u, l in pairs:
        while v >= val:
            out.append(u if upper else l)
            v -= val
    return "".join(out)


def marker_text(list_style: str, counter: int) -> str:
    """The literal glyph string that renders as the marker for the
    given ``jas:list-style`` value at 1-based ``counter``. Bullet
    styles ignore the counter; numbered styles format it per the
    §Bullets and numbered lists enumeration. Unknown styles return
    an empty string so the renderer skips drawing."""
    if list_style == "bullet-disc":         return "\u2022"
    if list_style == "bullet-open-circle":  return "\u25CB"
    if list_style == "bullet-square":       return "\u25A0"
    if list_style == "bullet-open-square":  return "\u25A1"
    if list_style == "bullet-dash":         return "\u2013"
    if list_style == "bullet-check":        return "\u2713"
    if list_style == "num-decimal":         return f"{counter}."
    if list_style == "num-lower-alpha":     return f"{to_alpha(counter, False)}."
    if list_style == "num-upper-alpha":     return f"{to_alpha(counter, True)}."
    if list_style == "num-lower-roman":     return f"{to_roman(counter, False)}."
    if list_style == "num-upper-roman":     return f"{to_roman(counter, True)}."
    return ""


def compute_counters(segs: list[ParagraphSegment]) -> list[int]:
    """Compute the 1-based counter for each numbered-list paragraph
    in ``segs``. Bullet and non-list paragraphs get 0. Per
    PARAGRAPH.md §Counter run rule: consecutive paragraphs with the
    same ``num-*`` list style continue counting; a different style
    or a bullet / no-style paragraph breaks the run."""
    counters: list[int] = []
    prev_num: str | None = None
    current = 0
    for seg in segs:
        style = seg.list_style
        if style is not None and style.startswith("num-"):
            if prev_num == style:
                current += 1
            else:
                current = 1
            counters.append(current)
            prev_num = style
        else:
            counters.append(0)
            prev_num = None
            current = 0
    return counters


# ── Phase 10: Justify path via Knuth-Plass composer ─────────


def _hyphen_penalty_from_bias(bias: int) -> float:
    """Map the dialog bias slider (0..6) to a KP penalty value.
    0 (Better Spacing) is cheap, 6 (Fewer Hyphens) is expensive."""
    return 50.0 + max(0, min(6, bias)) * (950.0 / 6.0)


def _last_line_justify_ratio(items: list, from_: int, to_: int,
                               line_width: float) -> float:
    """Custom ratio for the last line of a JUSTIFY_ALL paragraph.
    Excludes the fil-glue terminator so regular inter-word glues
    stretch / shrink to fill the line."""
    from algorithms.knuth_plass import KPBox, KPGlue
    nat = 0.0
    stretch_total = 0.0
    shrink_total = 0.0
    for ii in range(from_, to_):  # exclude trailing item `to_`
        item = items[ii]
        if isinstance(item, KPBox):
            nat += item.width
        elif isinstance(item, KPGlue):
            if item.stretch >= 1e8:  # fil-glue terminator, ignore
                continue
            nat += item.width
            stretch_total += item.stretch
            shrink_total += item.shrink
    slack = line_width - nat
    if slack > 0 and stretch_total > 0:
        return slack / stretch_total
    if slack < 0 and shrink_total > 0:
        return slack / shrink_total
    return 0.0


def _justify_layout_segment(
    content: str,
    max_width: float,
    font_size: float,
    seg: ParagraphSegment,
    measure: Callable[[str], float],
    first_line_extra: float = 0.0,
) -> TextLayout | None:
    """Justify-mode line layout via the every-line composer. Returns
    ``None`` when no feasible composition exists (caller falls back
    to greedy first-fit). Mirrors Rust ``justify_layout``.

    The caller moves the first line by ``first_line_extra``. An indented one
    has so much less room; a hanging one breaks as early as if it did not hang,
    and is then stretched on to the right margin (PARAGRAPH.md, "The room of an
    indented first line")."""
    from algorithms.knuth_plass import (
        compose, KPBox, KPGlue, KPOpts, KPPenalty, PENALTY_INFINITY,
    )
    from algorithms.hyphenator import (
        EN_US_PATTERNS_SAMPLE, hyphenate as _hyphenate,
    )

    line_height = font_size
    ascent = font_size * 0.8
    chars = list(content)
    n = len(chars)
    if n == 0:
        info = LineInfo(start=0, end=0, hard_break=False,
                         top=0.0, baseline_y=ascent,
                         height=line_height, width=0.0,
                         glyph_start=0, glyph_end=0)
        return TextLayout(glyphs=[], lines=[info],
                          font_size=font_size, char_count=0)

    widths = letter_widths(content, measure)
    space_w = measure(" ")
    desired_w = space_w * seg.word_spacing_desired / 100.0
    stretch_w = space_w * (seg.word_spacing_max - seg.word_spacing_desired) / 100.0
    shrink_w = space_w * (seg.word_spacing_desired - seg.word_spacing_min) / 100.0
    hyphen_w = measure("-")
    hyphen_pen = _hyphen_penalty_from_bias(seg.hyphenate_bias)

    # Sub-paragraphs split on '\n'.
    para_starts = [0]
    for i, c in enumerate(chars):
        if c == "\n":
            para_starts.append(i + 1)
    para_starts.append(n + 1)

    all_glyphs: list[Glyph] = []
    all_lines: list[LineInfo] = []
    next_line_no = 0

    for k in range(len(para_starts) - 1):
        para_start = para_starts[k]
        para_end_excl = min(max(0, para_starts[k + 1] - 1), n)
        if para_start > n:
            break
        slice_chars = chars[para_start:para_end_excl]

        items: list = []
        i = 0
        while i < len(slice_chars):
            if slice_chars[i].isspace():
                j = i
                while j < len(slice_chars) and slice_chars[j].isspace():
                    j += 1
                items.append(KPGlue(width=desired_w, stretch=stretch_w,
                                     shrink=shrink_w,
                                     char_idx=para_start + i))
                i = j
                continue
            word_start = i
            while i < len(slice_chars) and not slice_chars[i].isspace():
                i += 1
            word = "".join(slice_chars[word_start:i])
            word_w = sum(widths[para_start + word_start:para_start + i])
            # Hyphenation candidates inside the word. Capitalized
            # words (proper nouns) are excluded unless explicitly
            # allowed — without this, "Trump" hyphenates to
            # "T-rump" via the sample pattern set.
            starts_capital = bool(word) and word[0].isupper()
            if (seg.hyphenate
                    and len(word) >= seg.hyphenate_min_word
                    and (getattr(seg, "hyphenate_capitalized", False)
                         or not starts_capital)):
                breaks = _hyphenate(word, EN_US_PATTERNS_SAMPLE,
                                     seg.hyphenate_min_before,
                                     seg.hyphenate_min_after)
                cur = 0
                for bi, is_break in enumerate(breaks):
                    if not is_break or bi == 0 or bi >= len(breaks) - 1:
                        continue
                    pre_w = sum(widths[para_start + word_start + cur:para_start + word_start + bi])
                    items.append(KPBox(width=pre_w,
                                        char_idx=para_start + word_start + cur))
                    items.append(KPPenalty(width=hyphen_w, value=hyphen_pen,
                                            flagged=True,
                                            char_idx=para_start + word_start + bi))
                    cur = bi
                items.append(KPBox(width=sum(widths[para_start + word_start + cur:para_start + i]),
                                    char_idx=para_start + word_start + cur))
            else:
                items.append(KPBox(width=word_w,
                                    char_idx=para_start + word_start))
        # End-of-paragraph terminator. The line-end penalty forces
        # KP to break here. A fil-glue lets the composer absorb
        # arbitrary slack into the last line — necessary for
        # feasibility when the paragraph contains an unbreakable
        # word wider than the line, or a short last line that can't
        # stretch to max_width within the regular glue cap. For
        # Justify All we'd rather omit the fil-glue so KP picks
        # compositions whose last line stretches reasonably from
        # regular glues (project_justify_all_kp_fix.md), but
        # leaving it out makes pathological inputs (a too-long
        # word, a too-short last line) fail KP and fall back to a
        # ragged-left greedy layout. Build both item lists and try
        # the no-fil-glue list first when JUSTIFY is asked; on
        # failure retry with fil-glue.
        terminator_idx = para_start + len(slice_chars)
        items_with_fg = list(items)
        items_with_fg.append(KPGlue(width=0.0, stretch=1e9, shrink=0.0,
                                     char_idx=terminator_idx))
        items_with_fg.append(KPPenalty(width=0.0, value=-PENALTY_INFINITY,
                                        flagged=False,
                                        char_idx=terminator_idx))
        items_no_fg = list(items)
        items_no_fg.append(KPPenalty(width=0.0, value=-PENALTY_INFINITY,
                                      flagged=False,
                                      char_idx=terminator_idx))

        # Only the very first line of the very first sub-paragraph
        # carries the indent — subsequent sub-paragraphs (split on
        # '\n') start a fresh line at the normal left edge.
        if k == 0 and first_line_extra > 0.0:
            line_widths = [max(0.0, max_width - first_line_extra), max_width]
        else:
            line_widths = [max_width]

        def _try_compose(items_list):
            opts = KPOpts()
            br = compose(items_list, line_widths, opts)
            if br is None or not br:
                opts = KPOpts()
                opts.max_ratio = 100.0
                br = compose(items_list, line_widths, opts)
            return br if br else None

        if seg.last_line_align == TextAlign.JUSTIFY:
            breaks = _try_compose(items_no_fg)
            items = items_no_fg
            if not breaks:
                breaks = _try_compose(items_with_fg)
                items = items_with_fg
        else:
            breaks = _try_compose(items_with_fg)
            items = items_with_fg
        if not breaks:
            return None

        prev_break: int | None = None
        line_count = len(breaks)
        for lidx, br in enumerate(breaks):
            is_last = lidx == line_count - 1
            from_ = (prev_break + 1) if prev_break is not None else 0
            to_ = br.item_idx
            is_first = k == 0 and lidx == 0
            line_width = max(0.0, max_width - first_line_extra) if is_first else max_width
            # A stretched line fills its room with what stands between its
            # hanging characters (TEXT_LAYOUT.md, "Hanging punctuation").
            stretched = not is_last or seg.last_line_align == TextAlign.JUSTIFY
            hyphen = items[to_].width if isinstance(items[to_], KPPenalty) else 0.0
            # Blanks at the end of a stretched last line are trailing spaces too:
            # the items from here on take no room.
            words_end = to_
            if stretched and is_last:
                boxes = [ii for ii in range(from_, to_) if isinstance(items[ii], KPBox)]
                words_end = boxes[-1] + 1 if boxes else from_
            hung = 0.0
            first, end = items[from_].char_idx, items[words_end].char_idx
            if seg.hanging_punctuation and stretched and first < end:
                if is_left_hanger(content[first]):
                    hung += widths[first]
                if hyphen == 0.0 and is_right_hanger(content[end - 1]):
                    hung += widths[end - 1]
            x = 0.0
            line_start_char = items[from_].char_idx
            line_end_char = items[from_].char_idx
            glyph_start = len(all_glyphs)
            top = next_line_no * line_height
            baseline_y = top + ascent
            for ii in range(from_, to_ + 1):
                item = items[ii]
                is_trailing = ii == to_
                if isinstance(item, KPBox):
                    chunk_end = (items[ii + 1].char_idx
                                  if ii + 1 < len(items)
                                  else (n + para_start))
                    ci = item.char_idx
                    box_end = min(chunk_end, para_start + len(slice_chars))
                    for pos in range(ci, box_end):
                        all_glyphs.append(Glyph(
                            idx=pos, line=next_line_no,
                            x=x, right=x + widths[pos],
                            baseline_y=baseline_y, top=top,
                            height=line_height,
                            is_trailing_space=False))
                        x += widths[pos]
                        line_end_char = pos + 1
                    ci = box_end
                elif isinstance(item, KPGlue):
                    run_end = (items[ii + 1].char_idx
                                if ii + 1 < len(items)
                                else (para_start + len(slice_chars)))
                    if ii >= words_end:
                        wi = item.char_idx
                        while wi < run_end:
                            all_glyphs.append(Glyph(
                                idx=wi, line=next_line_no,
                                x=x, right=x,
                                baseline_y=baseline_y, top=top,
                                height=line_height,
                                is_trailing_space=True))
                            wi += 1
                        line_end_char = run_end
                    else:
                        if not stretched:
                            r = 0.0
                        elif is_last or (is_first and first_line_extra < 0.0) or hung > 0.0:
                            r = _last_line_justify_ratio(
                                items, from_, words_end, line_width - hyphen + hung)
                        else:
                            r = br.ratio
                        adj = (item.width + r * item.stretch
                               if r >= 0 else item.width + r * item.shrink)
                        wi = item.char_idx
                        placed_first = False
                        while wi < run_end:
                            cw = adj if not placed_first else 0.0
                            all_glyphs.append(Glyph(
                                idx=wi, line=next_line_no,
                                x=x, right=x + cw,
                                baseline_y=baseline_y, top=top,
                                height=line_height,
                                is_trailing_space=False))
                            if not placed_first:
                                x += cw
                                placed_first = True
                            wi += 1
                        line_end_char = run_end
                elif isinstance(item, KPPenalty):
                    if is_trailing and item.width > 0:
                        all_glyphs.append(Glyph(
                            idx=item.char_idx, line=next_line_no,
                            x=x, right=x + item.width,
                            baseline_y=baseline_y, top=top,
                            height=line_height,
                            is_trailing_space=False))
                        x += item.width
            glyph_end = len(all_glyphs)
            hard_break = (is_last and para_end_excl < n
                          and chars[para_end_excl] == "\n")
            # The renderer needs to draw a visible hyphen at end of
            # line when the composer broke inside a word at a
            # hyphenation penalty. The penalty's ``width`` is the
            # hyphen advance (already baked into x), and ``width > 0``
            # distinguishes a hyphen penalty from the terminator
            # penalty (zero width). Source content has no hyphen at
            # this position, so without the explicit signal the
            # renderer would draw "exam" instead of "exam-".
            trailing_hyphen = False
            if to_ < len(items):
                term = items[to_]
                if isinstance(term, KPPenalty) and term.width > 0:
                    trailing_hyphen = True
            all_lines.append(LineInfo(
                start=line_start_char, end=line_end_char,
                hard_break=hard_break,
                top=top, baseline_y=baseline_y,
                height=line_height, width=x,
                glyph_start=glyph_start, glyph_end=glyph_end,
                trailing_hyphen=trailing_hyphen))
            next_line_no += 1
            prev_break = to_

    if not all_lines:
        all_lines.append(LineInfo(
            start=0, end=0, hard_break=False,
            top=0.0, baseline_y=ascent, height=line_height,
            width=0.0, glyph_start=0, glyph_end=0))

    return TextLayout(
        glyphs=all_glyphs,
        lines=all_lines,
        font_size=font_size,
        char_count=n,
        cluster_ends=[e + 1 for e in grapheme_end_indices(content)],
    )


@dataclass(frozen=True)
class MovedRange:
    """One non-empty range of a single-line moved point text (``dx`` or a
    range's own transform), placed as the renderers draw it. ``transform`` maps
    range-local coordinates (baseline at y = 0, y down) into element-relative
    coordinates (origin at ``(elem.x, elem.y)``). Mirrors Rust ``MovedRange``."""
    start: int
    end: int
    size: float
    transform: object
    edges: tuple[float, ...]
    # Where each letter that has a part in this range begins and ends in the whole
    # text: one that begins or ends in a neighbour range reaches outside it.
    letters: tuple[tuple[int, int], ...]


def is_nudged(elem) -> bool:
    """Whether a range of a text on one line is moved along it (``dx``) or has
    a transform of its own. Mirrors Rust ``text_runs::is_nudged``."""
    return (
        not elem.is_area_text
        and "\n" not in elem.content
        and any(t.dx is not None or t.transform is not None for t in elem.tspans)
    )


def moved_ranges(elem, measure_face: Callable[[str, str, str, float], Callable[[str], float]]) -> list[MovedRange]:
    """Each non-empty range of a nudged single-line point text, in the frame the
    canvas draws it in (element-relative: add ``(elem.x, elem.y)`` for element
    space). Mirrors Rust ``text_runs::moved_ranges``."""
    from geometry.element import Transform
    parts = []
    at = 0
    for t in elem.tspans:
        if not t.content:
            continue
        family = t.font_family if t.font_family is not None else elem.font_family
        size = t.font_size if t.font_size is not None else elem.font_size
        weight = t.font_weight if t.font_weight is not None else elem.font_weight
        style = t.font_style if t.font_style is not None else (
            "italic" if elem.font_style in ("italic", "oblique") else "normal"
        )
        m = measure_face(family, weight, style, size)
        ws = letter_widths(t.content, m)
        width = sum(ws)
        dx_px = (t.dx or 0.0) * size
        end = at + len(ws)
        parts.append((t, at, end, size, dx_px, ws, width))
        at = end
    total = sum(dx_px + width for _, _, _, _, dx_px, _, width in parts)
    pen_x = elem.anchor_shift(total)
    out: list[MovedRange] = []
    ends = [e + 1 for e in grapheme_end_indices("".join(t.content for t in elem.tspans))]
    whole = list(zip([0, *ends], ends))
    for t, start, end, size, dx_px, ws, width in parts:
        pen_x += dx_px
        baseline_y = 0.8 * elem.font_size - (t.baseline_shift or 0.0)
        tr = Transform.translate(pen_x, baseline_y)
        if t.transform is not None:
            tr = tr.multiply(t.transform)
        if t.rotate:
            tr = tr.multiply(Transform.rotate(t.rotate))
        edges = [0.0]
        acc = 0.0
        for w in ws:
            acc += w
            edges.append(acc)
        letters = tuple((a, b) for a, b in whole if a < end and b > start)
        out.append(MovedRange(start=start, end=end, size=size, transform=tr, edges=tuple(edges), letters=letters))
        pen_x += width
    return out


def _parse_em(s: str) -> float | None:
    """Parse an em-valued CSS string (e.g. ``'0.5em'`` or ``'0.2'``)."""
    import math
    s = s.strip()
    if not s:
        return None
    if s.endswith("em"):
        s = s[:-2]
    try:
        v = float(s)
        return v if math.isfinite(v) else None
    except ValueError:
        return None


def _cased_tspan(elem, t) -> str:
    """Apply tspan-over-element case transform, mirroring Rust ``in_case`` and
    Swift ``applyTextTransform``."""
    tt = t.text_transform if t.text_transform is not None else elem.text_transform
    fv = t.font_variant if t.font_variant is not None else elem.font_variant
    if tt == "uppercase" or fv == "small-caps":
        return t.content.upper()
    if tt == "lowercase":
        return t.content.lower()
    return t.content


def moved_letters_box(
    elem,
    measure_face: Callable[[str, str, str, float], Callable[[str], float]],
) -> tuple[float, float, float, float] | None:
    """Element-relative ``(left, top, width, height)`` of a point text whenever
    something moves its letters from where a plain line of them would sit
    (nudged ``dx``/tspan transform, tracking/kerning, scale, baseline shift,
    case transform, per-tspan face overrides, or paragraph wrappers). Returns
    ``None`` when nothing does, so ``Text.bounds`` uses the plain widest-line
    fast path. Mirrors Rust ``text_runs::moved_letters_box`` and Swift
    ``movedLettersBox``."""
    if is_nudged(elem):
        ranges = moved_ranges(elem, measure_face)
        if not ranges:
            return (0.0, 0.0, 0.0, elem.font_size)
        min_x = float("inf")
        min_y = float("inf")
        max_x = float("-inf")
        max_y = float("-inf")
        for r in ranges:
            w = r.edges[-1] if r.edges else 0.0
            for lx, ly in ((0.0, -0.8 * r.size), (w, -0.8 * r.size),
                           (0.0, 0.2 * r.size), (w, 0.2 * r.size)):
                px, py = r.transform.apply_point(lx, ly)
                if px < min_x: min_x = px
                if py < min_y: min_y = py
                if px > max_x: max_x = px
                if py > max_y: max_y = py
        return (min_x, min_y, max_x - min_x, max_y - min_y)

    plain = all(
        s == ""
        for s in (
            elem.letter_spacing,
            elem.kerning,
            elem.horizontal_scale,
            elem.vertical_scale,
            elem.baseline_shift,
            elem.text_transform,
            elem.font_variant,
        )
    )
    has_para = any(t.jas_role == "paragraph" for t in elem.tspans)
    if plain and elem.render_is_flat() and not has_para:
        return None

    from geometry.element import _percent
    scale, dy = elem._baseline_shift()
    base_size = elem.font_size * scale
    spacing = ((_parse_em(elem.letter_spacing) or 0.0) + (_parse_em(elem.kerning) or 0.0)) * base_size
    shown = [_cased_tspan(elem, t) for t in elem.tspans]
    content = "".join(shown)
    base_style = "italic" if elem.font_style in ("italic", "oblique") else "normal"
    base_measure = measure_face(elem.font_family, elem.font_weight, base_style, base_size)
    widths: list[float] | None = None
    if not elem.render_is_flat() or spacing != 0.0:
        raw_widths: list[float] = []
        run_measures: list[tuple[str, Callable[[str], float]]] = []
        for t, text in zip(elem.tspans, shown):
            if not text:
                continue
            family = t.font_family if t.font_family is not None else elem.font_family
            size = t.font_size if t.font_size is not None else base_size
            weight = t.font_weight if t.font_weight is not None else elem.font_weight
            style = t.font_style if t.font_style is not None else base_style
            m = measure_face(family, weight, style, size)
            raw_widths.extend(letter_widths(text, m))
            run_measures.append((text, m))
        if spacing != 0.0:
            after = shaped_spacing_after_runs(run_measures, spacing)
            widths = [w + sp for w, sp in zip(raw_widths, after)]
        else:
            widths = raw_widths
    segments = build_paragraph_segments(elem.tspans, content, False, shown=shown)
    lay = layout_with_paragraphs(
        content, 0.0, elem._leading(base_size), segments, base_measure, per_char_widths=widths
    )
    left = float("inf")
    right = float("-inf")
    for line in lay.lines:
        if line.glyph_start < line.glyph_end:
            first = lay.glyphs[line.glyph_start]
            last = lay.glyphs[line.glyph_end - 1]
            shift = elem.anchor_shift(last.right - first.x)
            l_x = first.x + shift
            r_x = last.right + shift
        else:
            l_x = line.width
            r_x = line.width
        if l_x < left:
            left = l_x
        if r_x > right:
            right = r_x
    if has_para:
        for seg in segments:
            if seg.list_style and seg.char_end > seg.char_start:
                if seg.left_indent < left:
                    left = seg.left_indent
                if seg.left_indent > right:
                    right = seg.left_indent
    top_shift = 0.8 * elem.font_size * (1.0 - scale) + dy
    h = _percent(elem.horizontal_scale)
    v = _percent(elem.vertical_scale)
    height = elem._point_text_height(len(lay.lines))
    return (left * h, top_shift * v, (right - left) * h, height * v)


def moved_caret(elem, ranges: list[MovedRange], cursor: int) -> tuple[tuple[float, float], tuple[float, float]]:
    """Caret segment ``(top, bottom)`` in ``elem``'s own frame for a nudged
    text. Mirrors Rust ``text_runs::moved_caret``."""
    if not ranges:
        return ((elem.x, elem.y), (elem.x, elem.y + elem.font_size))
    chosen = None
    lx = 0.0
    for r in ranges:
        if r.start <= cursor < r.end:
            chosen = r
            lx = r.edges[cursor - r.start]
            break
    if chosen is None:
        chosen = ranges[-1]
        lx = chosen.edges[-1] if chosen.edges else 0.0
    tx, ty = chosen.transform.apply_point(lx, -0.8 * chosen.size)
    bx, by = chosen.transform.apply_point(lx, 0.2 * chosen.size)
    return ((elem.x + tx, elem.y + ty), (elem.x + bx, elem.y + by))


def moved_hit_test(elem, ranges: list[MovedRange], x: float, y: float) -> int:
    """Map a point ``(x, y)`` in ``elem``'s own frame to a cursor index for a
    nudged text. Mirrors Rust ``text_runs::moved_hit_test``."""
    import math
    if not ranges:
        return 0
    px, py = x - elem.x, y - elem.y
    best_dist = float("inf")
    best_idx = 0
    for r in ranges:
        y0, y1 = -0.8 * r.size, 0.2 * r.size
        inv = r.transform.inverse()
        for a, b in r.letters:
            x0, x1 = r.edges[max(a, r.start) - r.start], r.edges[min(b, r.end) - r.start]
            # A part that goes on with a letter of the range before is after it.
            before = b if a < r.start else a
            lo_x, hi_x = (x0, x1) if x0 <= x1 else (x1, x0)
            if inv is not None:
                lx, ly = inv.apply_point(px, py)
                cx = max(lo_x, min(hi_x, lx))
                cy = max(y0, min(y1, ly))
                wx, wy = r.transform.apply_point(cx, cy)
                dist = math.hypot(px - wx, py - wy)
                idx = before if lx < (x0 + x1) * 0.5 else b
            else:
                wx, wy = r.transform.apply_point((x0 + x1) * 0.5, (y0 + y1) * 0.5)
                dist = math.hypot(px - wx, py - wy)
                idx = before
            if dist < best_dist or (dist == 0.0 and best_dist == 0.0):
                best_dist = dist
                best_idx = idx
    return best_idx
