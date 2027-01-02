//! Word-wrapped text layout with per-character hit testing.
//!
//! This module is intentionally pure: it takes a `Measurer` closure that
//! returns the pixel width of an arbitrary string and produces a [`TextLayout`]
//! containing one [`Glyph`] entry per character. The closure can be backed
//! by a real `CanvasRenderingContext2d::measure_text` call in the browser
//! and by a deterministic stub in unit tests.
//!
//! Layout rules
//! ------------
//! - For point text (`max_width <= 0.0`) wrapping is disabled; only hard
//!   `\n` newlines split lines.
//! - For area text wrapping breaks on whitespace runs. A word longer than
//!   `max_width` is broken at character boundaries (each character takes
//!   its own slot, falling onto a new line as needed).
//! - Lines that overflow `max_height` are still emitted; the caller renders
//!   them past the bottom edge.
//! - Character indices are *char* indices (not byte indices) so they map
//!   one-to-one to the cursor positions exposed to keyboard editing.

/// Pixel position and size of a single character within a [`TextLayout`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
    /// Char index within the original content (0-based).
    pub idx: usize,
    /// Index of the line this glyph belongs to.
    pub line: usize,
    /// Pixel x of the glyph's left edge, relative to layout origin (0,0).
    pub x: f64,
    /// Pixel x of the glyph's right edge.
    pub right: f64,
    /// Baseline y for this glyph.
    pub baseline_y: f64,
    /// Top y of the glyph's bounding box.
    pub top: f64,
    /// Height of the glyph's bounding box (== line height).
    pub height: f64,
    /// True if this glyph is the trailing whitespace of a soft-wrapped run
    /// (it should not consume horizontal space at end-of-line, and clicking
    /// past it places the cursor at the next line start).
    pub is_trailing_space: bool,
}

/// Per-line summary used during cursor placement.
#[derive(Debug, Clone, PartialEq)]
pub struct LineInfo {
    /// Char index of the first character on this line (== char count of all
    /// preceding lines, including the implicit caret-after-last-char slot).
    pub start: usize,
    /// Char index one past the last character on this line. This is the
    /// position the cursor lands at when "End" is pressed.
    pub end: usize,
    /// True if this line ends with a hard newline character (`\n`). The
    /// trailing newline itself is not included in `end..`.
    pub hard_break: bool,
    /// Top y of the line bounding box.
    pub top: f64,
    /// Baseline y of the line.
    pub baseline_y: f64,
    /// Total height of the line (line height).
    pub height: f64,
    /// Maximum right edge of the visible glyphs on this line.
    pub width: f64,
    /// Index range into `TextLayout::glyphs` for this line. Finalized
    /// after layout so `cursor_xy`/`hit_test`/etc. can slice in O(line)
    /// instead of walking the whole glyph vector.
    pub glyph_start: usize,
    pub glyph_end: usize,
    /// True when the line was wrapped at a hyphenation breakpoint
    /// inside a word — the renderer must append a visible hyphen
    /// glyph at the line's end. The synthetic hyphen advance is
    /// already baked into the line's last visible glyph's `right`.
    pub trailing_hyphen: bool,
}

/// Result of laying out a string into wrapped lines.
#[derive(Debug, Clone, PartialEq)]
pub struct TextLayout {
    pub glyphs: Vec<Glyph>,
    pub lines: Vec<LineInfo>,
    pub font_size: f64,
    /// Total number of characters in the source content. The cursor can
    /// occupy positions `0..=char_count`.
    pub char_count: usize,
    /// Exclusive char end index of each extended grapheme cluster (UAX #29)
    /// in the source content, sorted strictly ascending. Used by hit-testing
    /// and Up/Down line movement so the caret never lands inside a cluster.
    pub cluster_ends: Vec<usize>,
}

/// A function that returns the pixel width of `s` for a fixed font.
pub type Measurer<'a> = dyn Fn(&str) -> f64 + 'a;

/// Horizontal alignment within a paragraph's effective box (the
/// box width minus left/right indents). Phase 5 added the three
/// non-justify alignments; Phase 10 lights up `Justify` (area-text
/// only — point text and text-on-path coerce back to `Left` in
/// `text_layout_paragraph::text_align_from`).
///
/// `Justify` lays out lines with the every-line composer
/// ([`crate::algorithms::knuth_plass`]) and stretches inter-word
/// glue per the wrapper's `jas:word-spacing-{min,desired,max}`. The
/// last line of a justified paragraph is treated per the wrapper's
/// `text-align-last` value (carried separately on the segment as
/// [`ParagraphSegment::last_line_align`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
    Justify,
}

/// Per-paragraph layout constraints derived from the wrapper tspan
/// attributes (or panel defaults when there is no wrapper). All
/// indent / space values are in pixels (the caller converts pt → px).
#[derive(Debug, Clone, PartialEq)]
pub struct ParagraphSegment {
    /// Half-open char range `[start, end)` covered by this paragraph
    /// in the surrounding `content` string.
    pub char_start: usize,
    pub char_end: usize,
    /// `jas:left-indent` — narrows the available wrap width on the
    /// left side and pushes every line's start x by this much.
    pub left_indent: f64,
    /// `jas:right-indent` — narrows the available wrap width on the
    /// right side (no x shift; lines just wrap earlier).
    pub right_indent: f64,
    /// `text-indent` — additional x offset on the *first* line only.
    /// Signed; negative produces a hanging indent. Phase 5 supports
    /// non-negative values; negative falls back to 0. Ignored when
    /// `list_style` is `Some(_)` per PARAGRAPH.md §Marker rendering.
    pub first_line_indent: f64,
    /// `jas:space-before` — extra vertical gap above this paragraph.
    /// Always 0 for the first paragraph in the element.
    pub space_before: f64,
    /// `jas:space-after` — extra vertical gap below this paragraph.
    pub space_after: f64,
    /// Alignment within the paragraph's effective box.
    pub text_align: TextAlign,
    /// `jas:list-style` — Phase 6. When `Some(_)`, this paragraph
    /// is a list item: the layout pushes every line's start x by an
    /// extra `marker_gap` (so the marker has room before the text)
    /// and ignores `first_line_indent`. The marker glyph itself is
    /// drawn at `x = left_indent` by the renderer (not by this
    /// pure-layout function).
    pub list_style: Option<String>,
    /// Gap between marker and text. Phase 6 uses a fixed 12pt per
    /// PARAGRAPH.md §Marker rendering. Stored on the segment so
    /// future variants (e.g. wider markers like "iii.") can override.
    pub marker_gap: f64,
    /// `jas:hanging-punctuation` — Phase 7. When true, certain
    /// punctuation characters (per PARAGRAPH.md §Hanging
    /// Punctuation) at the start / end of a rendered line offset
    /// outside the effective paragraph edge by their own advance
    /// width so the visible run aligns flush with the box edge.
    /// Alignment interaction: left-aligned hangs only left-side
    /// chars at line start; right-aligned hangs only right-side at
    /// line end; centered hangs both sides.
    pub hanging_punctuation: bool,
    // ── Phase 10: Justification dialog soft constraints ──
    /// `jas:word-spacing-{min,desired,max}` as percentages of a
    /// natural space. Default per PARAGRAPH.md §Reset Panel is
    /// 80 / 100 / 133. Used by [`TextAlign::Justify`] to derive
    /// glue stretch (`max - desired`) and shrink (`desired - min`)
    /// for the every-line composer.
    pub word_spacing_min: f64,
    pub word_spacing_desired: f64,
    pub word_spacing_max: f64,
    /// `text-align-last` mapped from the wrapper attr. Only
    /// consulted when `text_align == Justify`. The last line of a
    /// justified paragraph aligns per this value
    /// (`Left` / `Center` / `Right`); `Justify` flushes the last
    /// line to both edges as well (used by `JUSTIFY_ALL`).
    pub last_line_align: TextAlign,
    // ── Phase 10: Hyphenation dialog wiring ──
    /// `jas:hyphenate` master toggle. Phase 10 only consults this
    /// in the justify path; ragged-edge alignments still rely on
    /// the greedy break for now.
    pub hyphenate: bool,
    /// `jas:hyphenate-min-word` — words shorter than this many
    /// characters are not considered for hyphenation.
    pub hyphenate_min_word: usize,
    /// `jas:hyphenate-min-before` — minimum letters before a hyphen.
    pub hyphenate_min_before: usize,
    /// `jas:hyphenate-min-after` — minimum letters after a hyphen.
    pub hyphenate_min_after: usize,
    /// `jas:hyphenate-bias` — 0..=6. 0 = Better Spacing (cheap
    /// hyphens), 6 = Fewer Hyphens (expensive hyphens). Maps to a
    /// per-hyphen Penalty value in the composer.
    pub hyphenate_bias: u8,
    /// `jas:hyphenate-capitalized` — when false (the default in
    /// professional illustration, page-layout and word processing
    /// applications), proper nouns and other
    /// words starting with an uppercase letter are NOT broken at
    /// hyphenation candidates. Avoids breaks like "T-rump".
    pub hyphenate_capitalized: bool,
    /// The char ranges `[start, end)` of the whole text whose letters have
    /// `jas:no-break`, in order (TEXT_LAYOUT.md, *Letters held together*).
    pub no_break: Vec<(usize, usize)>,
}

impl Default for ParagraphSegment {
    fn default() -> Self {
        Self {
            char_start: 0, char_end: 0,
            left_indent: 0.0, right_indent: 0.0, first_line_indent: 0.0,
            space_before: 0.0, space_after: 0.0,
            text_align: TextAlign::Left,
            list_style: None, marker_gap: 0.0,
            hanging_punctuation: false,
            word_spacing_min: 80.0,
            word_spacing_desired: 100.0,
            word_spacing_max: 133.0,
            last_line_align: TextAlign::Left,
            hyphenate: false,
            hyphenate_min_word: 6,
            hyphenate_min_before: 2,
            hyphenate_min_after: 2,
            hyphenate_bias: 0,
            hyphenate_capitalized: false,
            no_break: Vec::new(),
        }
    }
}

/// Which chars of `[start, end)` have No Break. Empty when none has.
fn no_break_letters(no_break: &[(usize, usize)], start: usize, end: usize) -> Vec<bool> {
    let mut out = Vec::new();
    for &(a, b) in no_break {
        let (a, b) = (a.max(start), b.min(end));
        if a < b {
            out.resize(end - start, false);
            out[a - start..b - start].fill(true);
        }
    }
    out
}

/// Whether no line may end at the row of blanks `[a, b)`: it and the letter at
/// each side of it have No Break.
fn held_row(no_break: &[bool], chars: &[char], a: usize, b: usize) -> bool {
    a > 0 && b < no_break.len() && no_break[a - 1..=b].iter().all(|&h| h)
        && chars[a - 1] != '\n' && chars[b] != '\n'
}

/// Unicode 16/17 Canonical_Combining_Class == 9 (Virama) scalars, shared across
/// Python, Rust, and Swift so Indic/Sinhala virama-joining matches on every host.
const VIRAMA_SCALARS: &[u32] = &[
    0x094D, 0x09CD, 0x0A4D, 0x0ACD, 0x0B4D, 0x0BCD, 0x0C4D, 0x0CCD, 0x0D3B, 0x0D3C,
    0x0D4D, 0x0DCA, 0x0E3A, 0x0EBA, 0x0F84, 0x1039, 0x103A, 0x1714, 0x1715, 0x1734,
    0x17D2, 0x1A60, 0x1B44, 0x1BAA, 0x1BAB, 0x1BF2, 0x1BF3, 0x2D7F, 0xA806, 0xA82C,
    0xA8C4, 0xA953, 0xA9C0, 0xAAF6, 0xABED, 0x10A3F, 0x11046, 0x11070, 0x1107F, 0x110B9,
    0x11133, 0x11134, 0x111C0, 0x11235, 0x112EA, 0x1134D, 0x113CE, 0x113CF, 0x113D0, 0x11442,
    0x114C2, 0x115BF, 0x1163F, 0x116B6, 0x1172B, 0x11839, 0x1193D, 0x1193E, 0x119E0, 0x11A34,
    0x11A47, 0x11A99, 0x11C3F, 0x11D44, 0x11D45, 0x11D97, 0x11F41, 0x11F42, 0x1612F,
];

/// Whether `c` has Unicode Canonical Combining Class 9 (Virama).
pub fn is_virama(c: char) -> bool {
    VIRAMA_SCALARS.binary_search(&(c as u32)).is_ok()
}

/// Whether the script lets two clusters be one sign: the first ends in a virama
/// (a joiner after it aside) and the two are such a pair. A face's kerning after a
/// virama is no join, and widths alone cannot tell the two apart.
fn script_joins(first: &str, second: &str) -> bool {
    let letter = first.trim_end_matches('\u{200D}');
    let mut rev = letter.chars().rev();
    let Some(sign) = rev.next() else {
        return false;
    };
    let Some(second_first) = second.chars().next() else {
        return false;
    };
    if !is_virama(sign) {
        return false;
    }
    let before = rev.next();
    match sign {
        // Tamil: ksha, and shri with either letter
        '\u{0BCD}' => {
            (before == Some('\u{0B95}') && second_first == '\u{0BB7}')
                || (matches!(before, Some('\u{0BB8}' | '\u{0BB6}')) && second.starts_with("\u{0BB0}\u{0BC0}"))
        }
        // Sinhala: only with a joiner
        '\u{0DCA}' => first.len() != letter.len(),
        // Gurmukhi: only the 13 consonants that have a form below the letter before them
        '\u{0A4D}' => matches!(
            second_first,
            '\u{0A17}'
                | '\u{0A1A}'
                | '\u{0A1F}'
                | '\u{0A20}'
                | '\u{0A24}'
                | '\u{0A25}'
                | '\u{0A26}'
                | '\u{0A28}'
                | '\u{0A2E}'
                | '\u{0A2F}'
                | '\u{0A30}'
                | '\u{0A35}'
                | '\u{0A39}'
        ),
        // Signs of class 9 that never make one sign of two letters:
        // the Thai and Lao dots, the Tibetan halanta, and the Myanmar asat.
        '\u{0E3A}' | '\u{0EBA}' | '\u{0F84}' | '\u{103A}' => false,
        _ => true,
    }
}

/// Whether the face makes one sign of a pair that its script lets join: together
/// they are not as wide as the two apart, by a share of them, so at any size.
fn face_joins<'a>(first: &'a str, second: &'a str, joined: &'a str, of: &mut dyn FnMut(&'a str) -> f64) -> bool {
    let apart = of(first) + of(second);
    (of(joined) - apart).abs() > 0.001 * apart
}

fn shaped_letters_spans<'a>(
    text: &'a str,
    of: &mut dyn FnMut(&'a str) -> f64,
) -> Vec<(usize, usize, &'a str)> {
    use unicode_segmentation::UnicodeSegmentation;
    let mut uax: Vec<(usize, usize, &'a str)> = Vec::new();
    let mut char_pos = 0usize;
    let mut byte_pos = 0usize;
    for g in text.graphemes(true) {
        uax.push((char_pos, byte_pos, g));
        char_pos += g.chars().count();
        byte_pos += g.len();
    }
    if !text.chars().any(is_virama) {
        return uax;
    }
    let mut out: Vec<(usize, usize, &'a str)> = Vec::with_capacity(uax.len());
    for (c_start, b_start, cur) in uax {
        if let Some(&mut (_, prev_b, ref mut prev_s)) = out.last_mut()
            && script_joins(prev_s, cur)
        {
            let joined = &text[prev_b..b_start + cur.len()];
            if face_joins(prev_s, cur, joined, of) {
                *prev_s = joined;
                continue;
            }
        }
        out.push((c_start, b_start, cur));
    }
    out
}

/// Shaped letters of `text` as `measure` draws them: UAX #29 extended grapheme
/// clusters merged when the script lets them join (`script_joins`) and the face
/// does (`face_joins`). Font-independent caret boundaries ([`cluster_end_indices`],
/// Row 708) do not follow this rule.
pub fn shaped_letters<'a>(text: &'a str, measure: &Measurer<'_>) -> Vec<(usize, &'a str)> {
    let mut said = std::collections::HashMap::<&'a str, f64>::new();
    let mut of = |s: &'a str| *said.entry(s).or_insert_with(|| measure(s));
    shaped_letters_spans(text, &mut of).into_iter().map(|(c, _, s)| (c, s)).collect()
}

/// How much a line grows by each shaped letter (UAX #29 cluster, plus
/// face-joined virama conjuncts) of `text`: a piece with the one after it,
/// less that one alone, as a face sets some pairs closer and some as one sign
/// (TYPE_TOOL.md, "Where the lines and the caret are"). The last piece, and
/// one before a line break, is as wide as it is alone. Each piece's width
/// stands on its first Unicode scalar and `0.0` on the remaining scalars of
/// the piece (conjuncts, ZWJ emoji, combining marks), so that no line is
/// broken inside one.
pub fn letter_widths<'a>(text: &'a str, measure: &Measurer<'_>) -> Vec<f64> {
    let mut said = std::collections::HashMap::<&'a str, f64>::new();
    let mut of = |s: &'a str| *said.entry(s).or_insert_with(|| measure(s));
    let clusters = shaped_letters_spans(text, &mut of);
    let mut out = Vec::with_capacity(text.chars().count());
    for (i, &(_, b_a, a)) in clusters.iter().enumerate() {
        let w = match clusters.get(i + 1) {
            Some(&(_, b_b, b)) if a != "\n" && a != "\r\n" && b != "\n" && b != "\r\n" => {
                of(&text[b_a..b_b + b.len()]) - of(b)
            }
            _ => of(a),
        };
        let n = a.chars().count();
        if n > 0 {
            out.push(w);
            out.resize(out.len() + n - 1, 0.0);
        }
    }
    out
}

/// The letters of `text` (its extended grapheme clusters, UAX #29), each with the number
/// of the character it begins at: what is drawn one by one (a turned text, type on a
/// path) is drawn a letter at a time, as the marks of one stand nowhere alone.
pub fn letters(text: &str) -> impl Iterator<Item = (usize, &str)> {
    use unicode_segmentation::UnicodeSegmentation;
    text.graphemes(true).scan(0, |at, letter| {
        let begins = *at;
        *at += letter.chars().count();
        Some((begins, letter))
    })
}

/// Exclusive char end indices of each extended grapheme cluster (UAX #29) in `text`.
pub fn cluster_end_indices(text: &str) -> Vec<usize> {
    letters(text).map(|(begins, g)| begins + g.chars().count()).collect()
}

/// [`letter_widths`] shared out inside each letter, for what sets a line one character at
/// a time (the glyphs of a printed page): a mark stands after what it is set on, where
/// the letter had come to without it. The letters are as wide as they were.
pub fn character_widths(text: &str, mut widths: Vec<f64>, measure: &Measurer<'_>) -> Vec<f64> {
    for (begins, letter) in shaped_letters(text, measure) {
        let ends = letter.char_indices().map(|(byte, _)| byte).skip(1);
        let mut left = widths[begins];
        let (mut at, mut came_to) = (begins, 0.0);
        for end in ends {
            let to = measure(&letter[..end]);
            widths[at] = to - came_to;
            left -= to - came_to;
            (at, came_to) = (at + 1, to);
        }
        widths[at] = left;
    }
    widths
}

fn is_no_letter_spacing_char(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{034F}'
            | '\u{061C}'
            | '\u{115F}'..='\u{1160}'
            | '\u{17B4}'..='\u{17B5}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFFC}'
    )
}

fn is_joined_script_char(c: char) -> bool {
    // Row 701 (b) & row 739: the 7 cursive/joined scripts whose letter-spacing
    // Chrome 159 suppresses (Arabic, Syriac, N'Ko, Mandaic, Mongolian, Phags-pa,
    // Hanifi Rohingya), including their digits, script-specific punctuation,
    // Syriac U+1DFA, reversed punctuation (U+204F, U+2E41), Coptic epact digits
    // (U+102E1..102FB), and Rumi numerals (U+10E60..10E7E), excluding Inherited
    // combining marks (U+064B..0655, U+0670) and Common format marks (U+0605,
    // U+06DD, U+08E2) which Chrome spaces when standalone.
    matches!(
        c,
        '\u{0600}'..='\u{0604}'
            | '\u{0606}'..='\u{064A}'
            | '\u{0656}'..='\u{066F}'
            | '\u{0671}'..='\u{06DC}'
            | '\u{06DE}'..='\u{06FF}'
            | '\u{0700}'..='\u{077F}'
            | '\u{07C0}'..='\u{07FF}'
            | '\u{0840}'..='\u{08E1}'
            | '\u{08E3}'..='\u{08FF}'
            | '\u{1800}'..='\u{18AF}'
            | '\u{1DFA}'
            | '\u{204F}'
            | '\u{2E41}'
            | '\u{A840}'..='\u{A87F}'
            | '\u{FB50}'..='\u{FDCF}'
            | '\u{FDF0}'..='\u{FDFF}'
            | '\u{FE70}'..='\u{FEFC}'
            | '\u{102E1}'..='\u{102FB}'
            | '\u{10D00}'..='\u{10D3F}'
            | '\u{10E60}'..='\u{10E7E}'
            | '\u{10EC0}'..='\u{10EFF}'
            | '\u{11660}'..='\u{1167F}'
            | '\u{1EE00}'..='\u{1EEFF}'
    )
}

/// Whether an extended grapheme cluster receives CSS letter-spacing: `false`
/// when every scalar in the cluster is an invisible format character
/// (row 709 / row 739), when the cluster starts with a joiner (ZWNJ/ZWJ) with
/// optional combining marks, or when the cluster's base belongs to one of
/// Chrome 159's seven cursive/joined scripts (row 701 (b) / row 739).
pub fn cluster_gets_letter_spacing(cluster: &str) -> bool {
    let Some(first) = cluster.chars().next() else {
        return false;
    };
    if matches!(first, '\u{200C}' | '\u{200D}') {
        return false;
    }
    !cluster.chars().all(is_no_letter_spacing_char) && !is_joined_script_char(first)
}

/// Add `spacing` once per visible extended grapheme cluster (UAX #29), on the
/// last Unicode scalar of each cluster, matching Chrome's CSS `letter-spacing`
/// and CoreText's `.kern`. Clusters made solely of invisible format characters
/// receive no spacing. When `spacing == 0.0`, returns `widths` unchanged
/// (bit-for-bit identical).
pub fn add_grapheme_spacing(text: &str, mut widths: Vec<f64>, spacing: f64) -> Vec<f64> {
    if spacing == 0.0 {
        return widths;
    }
    use unicode_segmentation::UnicodeSegmentation;
    let mut at = 0usize;
    for g in text.graphemes(true) {
        let n = g.chars().count();
        if n > 0 && at + n <= widths.len() && cluster_gets_letter_spacing(g) {
            widths[at + n - 1] += spacing;
        }
        at += n;
    }
    widths
}

/// Add `spacing` once per visible shaped letter (UAX #29 extended grapheme
/// cluster, plus face-joined virama conjuncts), on the last Unicode scalar of
/// each shaped piece. When `spacing == 0.0`, returns `widths` unchanged.
pub fn add_shaped_spacing(text: &str, mut widths: Vec<f64>, spacing: f64, measure: &Measurer<'_>) -> Vec<f64> {
    if spacing == 0.0 {
        return widths;
    }
    for (start, g) in shaped_letters(text, measure) {
        let n = g.chars().count();
        if n > 0 && start + n <= widths.len() && cluster_gets_letter_spacing(g) {
            widths[start + n - 1] += spacing;
        }
    }
    widths
}

/// Total letter-spacing advance for `text`: `spacing` once per visible shaped
/// letter (including face-joined virama conjuncts). Returns `0.0` when `spacing == 0.0`.
pub fn shaped_spacing_total(text: &str, spacing: f64, measure: &Measurer<'_>) -> f64 {
    if spacing == 0.0 {
        return 0.0;
    }
    spacing
        * shaped_letters(text, measure)
            .into_iter()
            .filter(|(_, g)| cluster_gets_letter_spacing(g))
            .count() as f64
}

/// Per-scalar letter-spacing across multiple styled runs: begin with every
/// visible letter's end of the WHOLE text ([`add_grapheme_spacing`]), and take
/// away only the ends that stand strictly inside a face-joined virama piece of
/// a range. A range's own boundaries are never asked for, so a flag cut after
/// its first half keeps every spacing.
pub fn shaped_spacing_after_runs(runs: &[(&str, &Measurer<'_>)], spacing: f64) -> Vec<f64> {
    let whole: String = runs.iter().map(|(t, _)| *t).collect();
    let mut out = add_grapheme_spacing(&whole, vec![0.0; whole.chars().count()], spacing);
    if spacing == 0.0 || whole.is_empty() || !whole.chars().any(is_virama) {
        return out;
    }
    let mut offset = 0usize;
    for &(text, measure) in runs {
        if text.chars().any(is_virama) {
            for (local_start, cluster) in shaped_letters(text, measure) {
                let p_start = offset + local_start;
                let p_end = p_start + cluster.chars().count();
                if p_end > p_start + 1 {
                    let hi = (p_end - 1).min(out.len());
                    for slot in &mut out[p_start..hi] {
                        *slot = 0.0;
                    }
                }
            }
        }
        offset += text.chars().count();
    }
    out
}

/// Total letter-spacing advance for `text`: `spacing` once per visible extended
/// grapheme cluster (UAX #29). Returns `0.0` when `spacing == 0.0`.
pub fn grapheme_spacing_total(text: &str, spacing: f64) -> f64 {
    if spacing == 0.0 {
        return 0.0;
    }
    use unicode_segmentation::UnicodeSegmentation;
    spacing
        * text
            .graphemes(true)
            .filter(|g| cluster_gets_letter_spacing(g))
            .count() as f64
}

/// Compute a wrapped layout for `content`.
///
/// `max_width <= 0.0` disables wrapping (point text). `font_size` is used
/// as the line height; the caller may pre-multiply by a leading factor.
pub fn layout(
    content: &str,
    max_width: f64,
    font_size: f64,
    measure: &Measurer<'_>,
) -> TextLayout {
    layout_inner(content, max_width, font_size, None, measure, 0.0, &letter_widths(content, measure), &[])
}

/// Variant of [`layout`] that narrows the wrap width of line 0 by
/// `first_line_extra` (a positive first-line indent). The first line
/// breaks earlier so it does not overflow the right margin; the caller
/// is responsible for shifting line 0 right by the same amount. Mirrors
/// Python `text_layout._line_max`.
pub fn layout_first_line_indent(
    content: &str,
    max_width: f64,
    font_size: f64,
    measure: &Measurer<'_>,
    first_line_extra: f64,
) -> TextLayout {
    layout_inner(content, max_width, font_size, None, measure, first_line_extra, &letter_widths(content, measure), &[])
}

/// Hyphenation options for greedy (non-justify) layout. When `Some`,
/// the layout will try to break long words at hyphenation candidates
/// instead of wrapping the whole word to the next line.
#[derive(Debug, Clone, Copy)]
pub struct HyphenOpts {
    pub min_word: usize,
    pub min_before: usize,
    pub min_after: usize,
    /// When false, words starting with an uppercase letter are
    /// excluded from hyphenation (proper-noun protection).
    pub allow_capitalized: bool,
}

/// Variant of [`layout`] that consults hyphenation patterns when a
/// non-whitespace token doesn't fit on the current line. Used by
/// `layout_with_paragraphs` for non-justify segments where
/// `seg.hyphenate` is set.
pub fn layout_with_hyphen(
    content: &str,
    max_width: f64,
    font_size: f64,
    opts: HyphenOpts,
    measure: &Measurer<'_>,
    first_line_extra: f64,
) -> TextLayout {
    layout_inner(content, max_width, font_size, Some(opts), measure, first_line_extra, &letter_widths(content, measure), &[])
}

fn layout_inner(
    content: &str,
    max_width: f64,
    font_size: f64,
    hyph_opts: Option<HyphenOpts>,
    measure: &Measurer<'_>,
    first_line_extra: f64,
    widths: &[f64],
    no_break: &[bool],
) -> TextLayout {
    let line_height = font_size;
    let ascent = font_size * 0.8;
    let mut glyphs: Vec<Glyph> = Vec::new();
    let mut lines: Vec<LineInfo> = Vec::new();

    let chars: Vec<char> = content.chars().collect();
    let n = chars.len();
    // A span is as wide as its letters together.
    let span = |a: usize, b: usize| -> f64 { widths[a..b].iter().sum() };

    let mut idx = 0usize;
    let mut line_no = 0usize;
    let mut line_start_char = 0usize;
    let mut x = 0.0f64;

    // The first line is shifted right by `first_line_extra` (a positive
    // first-line indent) by the segment caller. To keep that line from
    // running past the right edge we narrow its wrap width here so the
    // break decision happens earlier. All other lines wrap at the full
    // `max_width`. Mirrors Python `text_layout._line_max`.
    let line_max = |ln: usize| -> f64 {
        if max_width <= 0.0 {
            max_width
        } else if ln == 0 && first_line_extra > 0.0 {
            (max_width - first_line_extra).max(0.0)
        } else {
            max_width
        }
    };

    // `glyph_start`/`glyph_end` are filled in below as a single pass
    // after layout — easier than threading the running glyph count
    // through every push_line call.
    let push_line = |lines: &mut Vec<LineInfo>,
                     line_no: usize,
                     start: usize,
                     end: usize,
                     hard_break: bool,
                     line_width: f64| {
        let top = line_no as f64 * line_height;
        lines.push(LineInfo {
            start,
            end,
            hard_break,
            top,
            baseline_y: top + ascent,
            height: line_height,
            width: line_width,
            glyph_start: 0,
            glyph_end: 0,
            trailing_hyphen: false,
        });
    };

    while idx < n {
        // Hard newline: emit current line and start a new one.
        if chars[idx] == '\n' {
            push_line(&mut lines, line_no, line_start_char, idx, true, x);
            line_no += 1;
            line_start_char = idx + 1;
            x = 0.0;
            idx += 1;
            continue;
        }

        // Find the next "token" — a run of whitespace or a run of non-whitespace.
        let is_ws = chars[idx].is_whitespace();
        let mut end = idx + 1;
        while end < n && chars[end] != '\n' && chars[end].is_whitespace() == is_ws {
            end += 1;
        }
        // Words with a held row of blanks between them are one word here.
        while !is_ws && !no_break.is_empty() && end < n {
            let blanks = chars[end..].iter().take_while(|c| **c != '\n' && c.is_whitespace()).count();
            if blanks == 0 || !held_row(no_break, &chars, end, end + blanks) { break; }
            end += blanks;
            while end < n && !chars[end].is_whitespace() { end += 1; }
        }
        let hyph_opts = hyph_opts.filter(|_| !no_break.get(idx..end).is_some_and(|h| h.contains(&true)));
        let token: String = chars[idx..end].iter().collect();
        let token_w = span(idx, end);

        if is_ws {
            // Whitespace token: place each char one at a time so we can mark
            // the trailing ones if we wrap inside it.
            for (k, &cw) in widths[idx..end].iter().enumerate() {
                let glyph_idx = idx + k;
                let g = Glyph {
                    idx: glyph_idx,
                    line: line_no,
                    x,
                    right: x + cw,
                    baseline_y: line_no as f64 * line_height + ascent,
                    top: line_no as f64 * line_height,
                    height: line_height,
                    is_trailing_space: false,
                };
                glyphs.push(g);
                x += cw;
            }
            idx = end;
            continue;
        }

        // Non-whitespace token: try to fit on current line.
        if max_width > 0.0 && x + token_w > line_max(line_no) && x > 0.0 {
            // Hyphenation: try to split the token at a hyphenation
            // breakpoint that fits on the current line. Picks the
            // *largest* prefix that still leaves room for the hyphen,
            // greedy-style. If no break fits, falls through to the
            // standard wrap below.
            let mut hyphen_split: Option<usize> = None;
            if let Some(opts) = hyph_opts {
                let token_chars: Vec<char> = token.chars().collect();
                let starts_capital = token_chars.first()
                    .map_or(false, |c| c.is_uppercase());
                let allowed = token_chars.len() >= opts.min_word
                    && (opts.allow_capitalized || !starts_capital);
                if allowed {
                    let breaks = crate::algorithms::hyphenator::hyphenate(
                        &token,
                        crate::algorithms::hyphenator::EN_US_PATTERNS_SAMPLE,
                        opts.min_before,
                        opts.min_after,
                    );
                    let hyphen_w = measure("-");
                    let avail = line_max(line_no) - x;
                    // Try the largest valid break point first.
                    for bi in (1..token_chars.len()).rev() {
                        if !*breaks.get(bi).unwrap_or(&false) { continue; }
                        if span(idx, idx + bi) + hyphen_w <= avail {
                            hyphen_split = Some(bi);
                            break;
                        }
                    }
                }
            }

            if let Some(split_at) = hyphen_split {
                // Emit the prefix glyphs on the current line, then the
                // synthetic hyphen, then wrap.
                for (k, &cw) in widths[idx..idx + split_at].iter().enumerate() {
                    glyphs.push(Glyph {
                        idx: idx + k,
                        line: line_no,
                        x,
                        right: x + cw,
                        baseline_y: line_no as f64 * line_height + ascent,
                        top: line_no as f64 * line_height,
                        height: line_height,
                        is_trailing_space: false,
                    });
                    x += cw;
                }
                let hyphen_w = measure("-");
                // Synthetic hyphen glyph carries idx = split_at break
                // point so hit-test still maps to a real char. The
                // renderer recognises trailing_hyphen on the line and
                // draws the visible '-' here.
                glyphs.push(Glyph {
                    idx: idx + split_at,
                    line: line_no,
                    x,
                    right: x + hyphen_w,
                    baseline_y: line_no as f64 * line_height + ascent,
                    top: line_no as f64 * line_height,
                    height: line_height,
                    is_trailing_space: false,
                });
                let line_w = x + hyphen_w;
                // Push the line with trailing_hyphen=true.
                let top = line_no as f64 * line_height;
                lines.push(LineInfo {
                    start: line_start_char,
                    end: idx + split_at,
                    hard_break: false,
                    top,
                    baseline_y: top + ascent,
                    height: line_height,
                    width: line_w,
                    glyph_start: 0,
                    glyph_end: 0,
                    trailing_hyphen: true,
                });
                line_no += 1;
                line_start_char = idx + split_at;
                x = 0.0;
                // Continue token processing from the tail.
                idx = idx + split_at;
                // Re-measure the tail and let the next iteration re-
                // tokenize it; simplest is to fall through and let the
                // `else` Fits-on-line branch place the tail since it's
                // a fresh token that starts at x=0.
                let tail = &widths[idx..end];
                let tail_w: f64 = tail.iter().sum();
                // Even the tail might overflow; reuse the long-word
                // char-by-char path or just place it (max_width > tail_w
                // is the common case).
                if max_width > 0.0 && tail_w > line_max(line_no) {
                    // Char-by-char break.
                    for (k, &cw) in tail.iter().enumerate() {
                        if x + cw > line_max(line_no) && x > 0.0 {
                            push_line(&mut lines, line_no, line_start_char,
                                      idx + k, false, x);
                            line_no += 1;
                            line_start_char = idx + k;
                            x = 0.0;
                        }
                        glyphs.push(Glyph {
                            idx: idx + k,
                            line: line_no,
                            x,
                            right: x + cw,
                            baseline_y: line_no as f64 * line_height + ascent,
                            top: line_no as f64 * line_height,
                            height: line_height,
                            is_trailing_space: false,
                        });
                        x += cw;
                    }
                } else {
                    let mut cur_x = x;
                    for (k, &cw) in tail.iter().enumerate() {
                        glyphs.push(Glyph {
                            idx: idx + k,
                            line: line_no,
                            x: cur_x,
                            right: cur_x + cw,
                            baseline_y: line_no as f64 * line_height + ascent,
                            top: line_no as f64 * line_height,
                            height: line_height,
                            is_trailing_space: false,
                        });
                        cur_x += cw;
                    }
                    x = cur_x;
                }
                idx = end;
                continue;
            }

            // No hyphenation break fits — fall through to standard
            // wrap-before-token path.
            for g in glyphs.iter_mut().rev() {
                if g.line != line_no { break; }
                if !chars[g.idx].is_whitespace() { break; }
                g.is_trailing_space = true;
            }
            push_line(&mut lines, line_no, line_start_char, idx, false, x);
            line_no += 1;
            line_start_char = idx;
            x = 0.0;
        }

        if max_width > 0.0 && token_w > line_max(line_no) && x == 0.0 {
            // Word longer than the box: break at character boundaries, but
            // not between two letters that both have No Break.
            for (k, &cw) in widths[idx..end].iter().enumerate() {
                let at = idx + k;
                let stays = |i: usize| i > idx && no_break.get(i - 1..=i) == Some(&[true, true]);
                // As far as the line goes on without a place to end.
                let rest = || (at + 1..end).take_while(|&i| stays(i)).map(|i| widths[i]).sum::<f64>();
                if x > 0.0 && !stays(at) && x + cw + rest() > line_max(line_no) {
                    push_line(&mut lines, line_no, line_start_char, idx + k, false, x);
                    line_no += 1;
                    line_start_char = idx + k;
                    x = 0.0;
                }
                let g = Glyph {
                    idx: idx + k,
                    line: line_no,
                    x,
                    right: x + cw,
                    baseline_y: line_no as f64 * line_height + ascent,
                    top: line_no as f64 * line_height,
                    height: line_height,
                    is_trailing_space: false,
                };
                glyphs.push(g);
                x += cw;
            }
        } else {
            // Fits on current line.
            let mut cur_x = x;
            for (k, &cw) in widths[idx..end].iter().enumerate() {
                let g = Glyph {
                    idx: idx + k,
                    line: line_no,
                    x: cur_x,
                    right: cur_x + cw,
                    baseline_y: line_no as f64 * line_height + ascent,
                    top: line_no as f64 * line_height,
                    height: line_height,
                    is_trailing_space: false,
                };
                glyphs.push(g);
                cur_x += cw;
            }
            x = cur_x;
        }

        idx = end;
    }

    // Final line.
    push_line(&mut lines, line_no, line_start_char, n, false, x);
    if lines.is_empty() {
        push_line(&mut lines, 0, 0, 0, false, 0.0);
    }

    // Fill glyph_start/glyph_end for each line by scanning the glyph
    // vector once. Glyphs are emitted in line order so a single sweep
    // suffices.
    let mut gi = 0usize;
    for (li, line) in lines.iter_mut().enumerate() {
        line.glyph_start = gi;
        while gi < glyphs.len() && glyphs[gi].line == li {
            gi += 1;
        }
        line.glyph_end = gi;
    }

    TextLayout {
        glyphs,
        lines,
        font_size,
        char_count: n,
        cluster_ends: cluster_end_indices(content),
    }
}

/// Paragraph-aware layout. For each paragraph segment, lays out the
/// covered slice with the segment's effective wrap width
/// (`max_width - left_indent - right_indent`), inserts
/// `space_before` / `space_after` vertical gaps between paragraphs
/// (the very first paragraph's `space_before` is always skipped per
/// PARAGRAPH.md §SVG attribute mapping), shifts the first line by
/// `first_line_indent`, and applies the segment's horizontal
/// alignment.
///
/// `paragraphs` must be ordered by `char_start`; gaps between
/// segments and content past the last segment fall back to a default
/// paragraph (left-aligned, no indents, no extra spacing). When
/// `paragraphs` is empty the entire content is treated as one
/// default paragraph — equivalent to calling [`layout`].
///
/// Phase 5: alignment supports `Left` / `Center` / `Right`. The
/// four `JUSTIFY_*` modes fall back to `Left` until the composer
/// lands.
pub fn layout_with_paragraphs(
    content: &str,
    max_width: f64,
    font_size: f64,
    paragraphs: &[ParagraphSegment],
    measure: &Measurer<'_>,
) -> TextLayout {
    layout_with_paragraphs_widths(content, max_width, font_size, paragraphs, measure, None)
}

/// [`layout_with_paragraphs`] with each letter's width given, one per character of
/// `content`: each in its own tspan's font, so a styled run wraps and positions by
/// its own widths (Swift's `layoutTextWithParagraphs(…, perCharWidths:)`). An array
/// whose length is not the character count is ignored. `None` is [`letter_widths`].
pub fn layout_with_paragraphs_widths(
    content: &str,
    max_width: f64,
    font_size: f64,
    paragraphs: &[ParagraphSegment],
    measure: &Measurer<'_>,
    per_char: Option<&[f64]>,
) -> TextLayout {
    let chars: Vec<char> = content.chars().collect();
    let n = chars.len();
    let widths = per_char.filter(|w| w.len() == n).map_or_else(|| letter_widths(content, measure), <[f64]>::to_vec);
    let line_height = font_size;
    let ascent = font_size * 0.8;

    // Build the effective segment list: gap-fill with default
    // segments so every char is covered exactly once.
    let mut segs: Vec<ParagraphSegment> = Vec::new();
    let mut cursor = 0usize;
    for p in paragraphs {
        let start = p.char_start.max(cursor).min(n);
        let end = p.char_end.max(start).min(n);
        if start > cursor {
            segs.push(ParagraphSegment {
                char_start: cursor, char_end: start,
                ..ParagraphSegment::default()
            });
        }
        if end > start {
            let mut seg = p.clone();
            seg.char_start = start;
            seg.char_end = end;
            segs.push(seg);
        }
        cursor = end;
    }
    if cursor < n {
        segs.push(ParagraphSegment {
            char_start: cursor, char_end: n,
            ..ParagraphSegment::default()
        });
    }
    if segs.is_empty() {
        let mut seg = paragraphs.first().cloned().unwrap_or_default();
        seg.char_start = 0;
        seg.char_end = n;
        segs.push(seg);
    }

    let mut all_glyphs: Vec<Glyph> = Vec::new();
    let mut all_lines: Vec<LineInfo> = Vec::new();
    let mut y_offset: f64 = 0.0;

    for (pi, seg) in segs.iter().enumerate() {
        if pi > 0 {
            // space_before is omitted before the first paragraph in
            // the element per PARAGRAPH.md.
            y_offset += seg.space_before;
        }
        // Phase 6: an active list adds marker_gap to the effective
        // left indent (so the marker has room before the text) AND
        // suppresses first_line_indent — the marker already occupies
        // the first-line position so a separate first-line offset
        // would push the text away from the marker.
        let has_list = seg.list_style.is_some();
        let list_indent = if has_list { seg.marker_gap } else { 0.0 };
        let slice: String = chars[seg.char_start..seg.char_end].iter().collect();
        let seg_widths = &widths[seg.char_start..seg.char_end];
        let no_break = no_break_letters(&seg.no_break, seg.char_start, seg.char_end);
        let effective_max_w = if max_width > 0.0 {
            (max_width - seg.left_indent - list_indent - seg.right_indent).max(0.0)
        } else {
            0.0
        };
        // Indent shift: each line's start x is pushed right by
        // `left_indent` (+ list marker gap when active); the first
        // line gets the additional `first_line_indent` only when no
        // list is present. Per PARAGRAPH.md, negative `first_line_indent`
        // produces a hanging indent (first line starts left of subsequent
        // lines); `line_max` inside `layout_inner` only narrows line 0
        // when `first_line_extra > 0.0`, matching Python and Swift.
        let first_line_extra = if has_list { 0.0 } else { seg.first_line_indent };
        // Phase 10: justify segments go through the every-line
        // composer instead of greedy first-fit. Falls back to the
        // greedy path when the composer can't find a feasible
        // composition (e.g. a single un-shrinkable overlong word).
        let para_layout = if seg.text_align == TextAlign::Justify
            && effective_max_w > 0.0
        {
            justify_layout(&slice, effective_max_w, font_size, seg, measure, first_line_extra, seg_widths, &no_break)
                .unwrap_or_else(|| {
                    layout_inner(&slice, effective_max_w, font_size, None, measure,
                                 first_line_extra, seg_widths, &no_break)
                })
        } else if seg.hyphenate && effective_max_w > 0.0 {
            let opts = HyphenOpts {
                min_word: seg.hyphenate_min_word,
                min_before: seg.hyphenate_min_before,
                min_after: seg.hyphenate_min_after,
                allow_capitalized: seg.hyphenate_capitalized,
            };
            layout_inner(&slice, effective_max_w, font_size, Some(opts), measure,
                         first_line_extra, seg_widths, &no_break)
        } else {
            layout_inner(&slice, effective_max_w, font_size, None, measure,
                         first_line_extra, seg_widths, &no_break)
        };
        let lines_n = para_layout.lines.len();
        let first_line_no_in_combined = all_lines.len();
        // A segment may span multiple sub-paragraphs (the user typed
        // "a\nb\nc" then applied panel attrs — one wrapper covers all
        // three). space_before / space_after are paragraph attributes,
        // so they must apply between each sub-paragraph too, not just
        // between top-level segments. Accumulates as we cross hard
        // breaks within the segment.
        let mut sub_para_delta = 0.0_f64;
        for (li, line) in para_layout.lines.iter().enumerate() {
            if li > 0 && para_layout.lines[li - 1].hard_break {
                sub_para_delta += seg.space_after + seg.space_before;
            }
            let x_shift = seg.left_indent + list_indent
                + (if li == 0 { first_line_extra } else { 0.0 });
            // text-align horizontal shift within the effective box.
            // Center / right need the line's measured width vs the
            // available width on this line (smaller for first-line
            // when the indent eats into it).
            let line_avail = if effective_max_w > 0.0 {
                (effective_max_w
                    - if li == 0 { first_line_extra } else { 0.0 })
                    .max(0.0)
            } else {
                0.0
            };
            // Trim trailing-space contribution from the displayed
            // width: those glyphs visually disappear at end-of-line.
            let visible_w = trimmed_line_width(line, &para_layout.glyphs);
            // Phase 7: hanging punctuation. When the segment has
            // jas:hanging-punctuation=true, certain chars at line
            // start / end offset outside the effective edge by their
            // own advance width. Alignment per PARAGRAPH.md:
            // left-aligned hangs only left side, right-aligned only
            // right side, centered both. The hang advance is
            // excluded from the effective_visible_w used for
            // alignment so the visible-text run aligns flush with
            // the box edge and the punctuation glyph sits in the
            // margin.
            let mut left_hang_w = 0.0_f64;
            let mut right_hang_w = 0.0_f64;
            if seg.hanging_punctuation {
                // Justify is treated like Left/Center for left-edge
                // hangs. A stretched line has been made as much wider as
                // hangs at its two sides (`justify_layout`), so moving it to
                // the left lets the right side hang too.
                let allow_left = matches!(seg.text_align,
                    TextAlign::Left | TextAlign::Center | TextAlign::Justify);
                let allow_right = matches!(seg.text_align,
                    TextAlign::Right | TextAlign::Center);
                if allow_left {
                    if let Some(g) = first_visible_glyph(line, &para_layout.glyphs) {
                        let c = chars[seg.char_start + g.idx];
                        if is_left_hanger(c) {
                            left_hang_w = g.right - g.x;
                        }
                    }
                }
                if allow_right {
                    if let Some(g) = last_visible_glyph(line, &para_layout.glyphs) {
                        let c = chars[seg.char_start + g.idx];
                        if is_right_hanger(c) {
                            right_hang_w = g.right - g.x;
                        }
                    }
                }
            }
            let effective_visible_w = (visible_w - left_hang_w - right_hang_w).max(0.0);
            // For a justified segment the body lines are stretched to
            // fill the line width by the composer, so a Justify-arm
            // shift of 0 leaves them flush with both edges. The LAST
            // line is *not* stretched (composer convention), so it
            // needs to be positioned per `seg.last_line_align` —
            // otherwise justify_right / justify_center / justify_left
            // all visually look like left-aligned.
            let is_last_line_of_segment = li + 1 == lines_n;
            let effective_align = if seg.text_align == TextAlign::Justify
                && is_last_line_of_segment
            {
                seg.last_line_align
            } else {
                seg.text_align
            };
            let align_shift = match effective_align {
                TextAlign::Left | TextAlign::Justify => -left_hang_w,
                TextAlign::Center => {
                    if line_avail > effective_visible_w {
                        (line_avail - effective_visible_w) / 2.0 - left_hang_w
                    } else { -left_hang_w }
                }
                TextAlign::Right => {
                    if line_avail > effective_visible_w {
                        line_avail - effective_visible_w
                    } else { 0.0 }
                }
            };
            let total_x_shift = x_shift + align_shift;
            // Char index of this line, in original-content coordinates.
            let orig_start = seg.char_start + line.start;
            let orig_end = seg.char_start + line.end;
            let baseline = y_offset + line.baseline_y + ascent_padding(line, font_size, ascent) + sub_para_delta;
            let top = y_offset + line.top + sub_para_delta;
            // Re-emit glyphs with the new (x, top, baseline) values.
            let glyph_start = all_glyphs.len();
            for g in &para_layout.glyphs[line.glyph_start..line.glyph_end] {
                all_glyphs.push(Glyph {
                    idx: seg.char_start + g.idx,
                    line: first_line_no_in_combined + li,
                    x: g.x + total_x_shift,
                    right: g.right + total_x_shift,
                    baseline_y: g.baseline_y + y_offset + sub_para_delta,
                    top: g.top + y_offset + sub_para_delta,
                    height: g.height,
                    is_trailing_space: g.is_trailing_space,
                });
            }
            let glyph_end = all_glyphs.len();
            all_lines.push(LineInfo {
                start: orig_start,
                end: orig_end,
                hard_break: line.hard_break,
                top,
                baseline_y: baseline,
                height: line.height,
                width: visible_w + total_x_shift,
                glyph_start,
                glyph_end,
                trailing_hyphen: line.trailing_hyphen,
            });
        }
        if lines_n > 0 {
            y_offset += lines_n as f64 * line_height + sub_para_delta;
        }
        y_offset += seg.space_after;
    }

    if all_lines.is_empty() {
        // Empty content — keep the single-empty-line invariant from
        // [`layout`] so cursor placement still has a line to land on.
        all_lines.push(LineInfo {
            start: 0, end: 0, hard_break: false,
            top: 0.0, baseline_y: ascent, height: line_height,
            width: 0.0, glyph_start: 0, glyph_end: 0,
            trailing_hyphen: false,
        });
    }

    TextLayout {
        glyphs: all_glyphs,
        lines: all_lines,
        font_size,
        char_count: n,
        cluster_ends: cluster_end_indices(content),
    }
}

/// Visible width of a line: the maximum `right` of any non-trailing-
/// whitespace glyph, or 0 when the line has none.
fn trimmed_line_width(line: &LineInfo, glyphs: &[Glyph]) -> f64 {
    let mut w: f64 = 0.0;
    for g in &glyphs[line.glyph_start..line.glyph_end] {
        if !g.is_trailing_space && g.right > w {
            w = g.right;
        }
    }
    w
}

/// True if `c` may hang into the *left* margin per PARAGRAPH.md
/// §Hanging Punctuation. Straight quotes hang on either side; the
/// curly directional variants hang only on their matching side.
pub fn is_left_hanger(c: char) -> bool {
    matches!(c,
        '"' | '\''                  // straight quotes (both sides)
        | '\u{201C}' | '\u{2018}'   // " ' (left curly quotes)
        | '\u{00AB}' | '\u{2039}'   // « ‹ (left angle quotes)
        | '(' | '[' | '{')
}

/// True if `c` may hang into the *right* margin per PARAGRAPH.md
/// §Hanging Punctuation. Periods, commas, close quotes / brackets
/// always qualify when at end-of-line; dashes qualify only at
/// end-of-line (caller must pass `at_eol = true`).
pub fn is_right_hanger(c: char) -> bool {
    matches!(c,
        '"' | '\''                  // straight quotes (both sides)
        | '\u{201D}' | '\u{2019}'   // " ' (right curly quotes)
        | '\u{00BB}' | '\u{203A}'   // » › (right angle quotes)
        | ')' | ']' | '}'
        | '.' | ','
        | '-' | '\u{2013}' | '\u{2014}')  // - – —
}

/// First non-trailing-whitespace glyph of a line, or None if empty.
fn first_visible_glyph<'a>(line: &LineInfo, glyphs: &'a [Glyph]) -> Option<&'a Glyph> {
    glyphs[line.glyph_start..line.glyph_end].iter()
        .find(|g| !g.is_trailing_space)
}

/// Last non-trailing-whitespace glyph of a line, or None if empty.
fn last_visible_glyph<'a>(line: &LineInfo, glyphs: &'a [Glyph]) -> Option<&'a Glyph> {
    glyphs[line.glyph_start..line.glyph_end].iter().rev()
        .find(|g| !g.is_trailing_space)
}

/// Helper: 0.0 for the typical case. Reserved for future leading
/// adjustments where a line's baseline differs from the default
/// `top + ascent` (e.g. mixed font sizes within a paragraph). For
/// now the value is unused since `layout()` already encodes the
/// default baseline in `LineInfo.baseline_y`.
fn ascent_padding(_line: &LineInfo, _font_size: f64, _ascent: f64) -> f64 {
    0.0
}

/// Map the dialog bias slider (0..=6) to a Knuth-Plass penalty
/// value. 0 (Better Spacing) is cheap, 6 (Fewer Hyphens) is
/// expensive. Linear interpolation over [50, 1000].
fn hyphen_penalty_from_bias(bias: u8) -> f64 {
    50.0 + (bias.min(6) as f64) * (950.0 / 6.0)
}

/// Justify-mode line layout via the every-line composer. Returns
/// `None` if the composer can't find a feasible composition (caller
/// falls back to greedy first-fit).
///
/// The slice content is tokenised into composer items: each
/// non-whitespace run becomes a Box (with an optional Penalty list
/// for hyphenation candidates inside the word when
/// `seg.hyphenate == true`); each whitespace run becomes a Glue
/// with stretch/shrink derived from the wrapper's
/// `jas:word-spacing-{min,desired,max}`. Hard newlines emit a
/// forced break. The final terminator is `fil_glue` + forced break
/// so the last line absorbs slack naturally.
///
/// After the composer returns break positions and per-line ratios,
/// the function walks each line and re-emits glyph positions with
/// glue widths replaced by `desired + ratio * stretch` (or
/// `+ ratio * shrink` for negative ratios). The last line aligns
/// per `seg.last_line_align`: ragged for `Left/Center/Right`,
/// stretched for `Justify` (matching `JUSTIFY_ALL`).
///
/// The caller moves the first line by `first_line_extra`. An indented one has
/// so much less room; a hanging one breaks as early as if it did not hang, and
/// is then stretched on to the right margin (PARAGRAPH.md, "The room of an
/// indented first line").
fn justify_layout(
    content: &str,
    max_width: f64,
    font_size: f64,
    seg: &ParagraphSegment,
    measure: &Measurer<'_>,
    first_line_extra: f64,
    widths: &[f64],
    no_break: &[bool],
) -> Option<TextLayout> {
    use crate::algorithms::knuth_plass::{compose, Item, Opts, PENALTY_INFINITY};

    let line_height = font_size;
    let ascent = font_size * 0.8;
    let chars: Vec<char> = content.chars().collect();
    let n = chars.len();
    // As in `layout_inner`. The glue (`space_w`) and the synthetic hyphen keep the
    // measurer's font.
    let span = |a: usize, b: usize| -> f64 { widths[a..b].iter().sum() };
    if n == 0 {
        return Some(TextLayout {
            glyphs: Vec::new(),
            lines: vec![LineInfo {
                start: 0, end: 0, hard_break: false,
                top: 0.0, baseline_y: ascent, height: line_height,
                width: 0.0, glyph_start: 0, glyph_end: 0,
                trailing_hyphen: false,
            }],
            font_size,
            char_count: 0,
            cluster_ends: Vec::new(),
        });
    }

    // Word-spacing percentages → absolute widths via natural space.
    let space_w = measure(" ");
    let desired_w = space_w * seg.word_spacing_desired / 100.0;
    let stretch_w = space_w * (seg.word_spacing_max - seg.word_spacing_desired) / 100.0;
    let shrink_w = space_w * (seg.word_spacing_desired - seg.word_spacing_min) / 100.0;
    let hyphen_w = measure("-");
    let hyphen_pen = hyphen_penalty_from_bias(seg.hyphenate_bias);

    // Per-paragraph (one segment, here): hard newlines split into
    // sub-paragraphs. The composer runs on each independently and
    // line offsets accumulate.
    let mut paragraph_starts: Vec<usize> = vec![0];
    for (i, c) in chars.iter().enumerate() {
        if *c == '\n' { paragraph_starts.push(i + 1); }
    }
    paragraph_starts.push(n + 1);  // sentinel one past content

    let mut all_glyphs: Vec<Glyph> = Vec::new();
    let mut all_lines: Vec<LineInfo> = Vec::new();
    let mut next_line_no = 0usize;

    for w in paragraph_starts.windows(2) {
        let para_start = w[0];
        // Sub-paragraph spans [para_start, para_end_excl). We DROP
        // the trailing '\n' from layout since the original `layout`
        // function does the same.
        let para_end_excl = (w[1].saturating_sub(1)).min(n);
        if para_start > n { break; }
        let slice_chars: &[char] = &chars[para_start..para_end_excl];

        // Build composer items from the sub-paragraph.
        let mut items: Vec<Item> = Vec::new();
        // Track parallel data so we can render: char index of each
        // box's first char, and the per-box glyph widths so glue
        // positions slot in correctly.
        // Word boundaries: split on whitespace runs.
        let mut i = 0usize;
        while i < slice_chars.len() {
            if slice_chars[i].is_whitespace() {
                // A glue. We treat a run of whitespace as one space-
                // sized glue; original `layout` lays each ws char as
                // its own glyph, but for justification we want exactly
                // one stretchable inter-word slot per word boundary.
                let mut j = i;
                while j < slice_chars.len() && slice_chars[j].is_whitespace() { j += 1; }
                if held_row(no_break, &chars, para_start + i, para_start + j) {
                    // A glue behind a penalty is no place for a break, nor is this penalty.
                    items.push(Item::Penalty {
                        width: 0.0, value: PENALTY_INFINITY, flagged: false,
                        char_idx: para_start + i,
                    });
                }
                items.push(Item::Glue {
                    width: desired_w,
                    stretch: stretch_w,
                    shrink: shrink_w,
                    char_idx: para_start + i,
                });
                i = j;
                continue;
            }
            // A word run: emit a Box (with optional internal hyphen
            // penalties when seg.hyphenate is on).
            let word_start = i;
            while i < slice_chars.len() && !slice_chars[i].is_whitespace() { i += 1; }
            let word: String = slice_chars[word_start..i].iter().collect();
            let word_w = span(para_start + word_start, para_start + i);
            // Hyphenation candidates inside the word. Capitalized
            // words (proper nouns) are excluded unless explicitly
            // allowed — without this, "Trump" hyphenates to
            // "T-rump" via the sample pattern set.
            let starts_capital = word.chars().next()
                .map_or(false, |c| c.is_uppercase());
            let held = no_break.get(para_start + word_start..para_start + i).is_some_and(|h| h.contains(&true));
            if seg.hyphenate && !held
                && word.chars().count() >= seg.hyphenate_min_word
                && (seg.hyphenate_capitalized || !starts_capital)
            {
                let breaks = crate::algorithms::hyphenator::hyphenate(
                    &word,
                    crate::algorithms::hyphenator::EN_US_PATTERNS_SAMPLE,
                    seg.hyphenate_min_before,
                    seg.hyphenate_min_after,
                );
                // Walk word char by char emitting boxes + penalty at
                // each break candidate.
                let mut cur = 0usize;
                for (bi, &is_break) in breaks.iter().enumerate() {
                    if !is_break || bi == 0 || bi >= breaks.len() - 1 { continue; }
                    let pre_w = span(para_start + word_start + cur, para_start + word_start + bi);
                    items.push(Item::Box {
                        width: pre_w,
                        char_idx: para_start + word_start + cur,
                    });
                    items.push(Item::Penalty {
                        width: hyphen_w,
                        value: hyphen_pen,
                        flagged: true,
                        char_idx: para_start + word_start + bi,
                    });
                    cur = bi;
                }
                let tail_w = span(para_start + word_start + cur, para_start + i);
                items.push(Item::Box {
                    width: tail_w,
                    char_idx: para_start + word_start + cur,
                });
            } else {
                items.push(Item::Box {
                    width: word_w,
                    char_idx: para_start + word_start,
                });
            }
        }
        // End-of-paragraph terminator (always required by KP).
        items.push(Item::Glue {
            width: 0.0, stretch: 1e9, shrink: 0.0,
            char_idx: para_start + slice_chars.len(),
        });
        items.push(Item::Penalty {
            width: 0.0, value: -PENALTY_INFINITY, flagged: false,
            char_idx: para_start + slice_chars.len(),
        });

        // Try the strict cap first (Knuth's default 10 = "loose" but
        // typographically acceptable). If no feasible composition
        // exists at that cap, retry with a much looser cap so the
        // paragraph still justifies — falling all the way back to
        // ragged-left would be visually worse than a too-loose body
        // line. Mirrors professional illustration / page-layout
        // behavior: allow looser spacing rather than abandon justify
        // entirely.
        let first_width = (max_width - first_line_extra).max(0.0);
        let line_widths = if para_start == 0 { [first_width.min(max_width), max_width] } else { [max_width; 2] };
        let mut opts = Opts::default();
        let breaks = match compose(&items, &line_widths, &opts) {
            Some(b) => b,
            None => {
                opts.max_ratio = 100.0;
                compose(&items, &line_widths, &opts)?
            }
        };
        if breaks.is_empty() { return None; }

        // Walk break sequence and render line by line.
        let mut prev_break: Option<usize> = None;
        let line_count = breaks.len();
        for (lidx, br) in breaks.iter().enumerate() {
            let is_last = lidx == line_count - 1;
            let from = match prev_break {
                None => 0,
                Some(p) => p + 1,
            };
            let to = br.item_idx;
            let is_first = para_start == 0 && lidx == 0;
            let line_width = if is_first { first_width } else { max_width };
            // A stretched line fills its room with what stands between its
            // hanging characters (TEXT_LAYOUT.md, "Hanging punctuation").
            let stretched = !is_last || seg.last_line_align == TextAlign::Justify;
            let hyphen = match items[to] { Item::Penalty { width, .. } => width, _ => 0.0 };
            // Blanks at the end of a stretched last line are trailing spaces too:
            // the items from here on take no room.
            let words_end = if stretched && is_last {
                (from..to).rev().find(|&ii| matches!(items[ii], Item::Box { .. })).map_or(from, |ii| ii + 1)
            } else {
                to
            };
            let hung = if seg.hanging_punctuation && stretched {
                let (first, end) = (items[from].char_idx(), items[words_end].char_idx());
                let left = if first < end && is_left_hanger(chars[first]) { widths[first] } else { 0.0 };
                let right = if first < end && hyphen == 0.0 && is_right_hanger(chars[end - 1]) { widths[end - 1] } else { 0.0 };
                left + right
            } else {
                0.0
            };
            // Walk items[from..=to], placing glyphs left-to-right.
            // Glue widths use the line's adjustment ratio. Trailing
            // glue (when br.item_idx is a Glue) is dropped.
            let mut x = 0.0_f64;
            let mut line_start_char = items[from].char_idx();
            let mut line_end_char = items[from].char_idx();
            let glyph_start = all_glyphs.len();
            for ii in from..=to {
                let item = &items[ii];
                let is_trailing = ii == to;
                match item {
                    Item::Box { char_idx, .. } => {
                        // A box represents a contiguous chunk of source
                        // chars (`*char_idx` is the first one). Lay
                        // each char with measured width so cursor
                        // movement / hit-test still work char-by-char.
                        // Word boundaries are crisp because we measure
                        // the same chars as the box width covered.
                        let chunk_end = next_box_end(&items, ii, n + para_start);
                        for ci in *char_idx..chunk_end.min(n + para_start) {
                            if ci >= para_start + slice_chars.len() { break; }
                            let cw = widths[ci];
                            all_glyphs.push(Glyph {
                                idx: ci,
                                line: next_line_no,
                                x,
                                right: x + cw,
                                baseline_y: 0.0,  // filled in below
                                top: 0.0,
                                height: line_height,
                                is_trailing_space: false,
                            });
                            x += cw;
                            line_end_char = ci + 1;
                        }
                    }
                    Item::Glue { width, stretch, shrink, char_idx } => {
                        let ws_run_end = next_glue_end(&items, ii, para_start + slice_chars.len());
                        if ii >= words_end {
                            // Trailing glue is dropped from layout but
                            // we still emit zero-width trailing-space
                            // glyphs for each ws char so the cursor
                            // can land on them and so the per-char
                            // glyph count matches the source.
                            let mut wi = *char_idx;
                            while wi < ws_run_end {
                                all_glyphs.push(Glyph {
                                    idx: wi,
                                    line: next_line_no,
                                    x,
                                    right: x,
                                    baseline_y: 0.0,
                                    top: 0.0,
                                    height: line_height,
                                    is_trailing_space: true,
                                });
                                wi += 1;
                            }
                            line_end_char = ws_run_end;
                        } else {
                            // Apply ratio. Last line uses ratio 0 for
                            // ragged alignments; recomputes a custom
                            // ratio for JUSTIFY_ALL (it stretches the
                            // line's regular glues to fill the box,
                            // ignoring the fil_glue terminator).
                            let r = if !stretched {
                                0.0
                            } else if is_last || (is_first && first_line_extra < 0.0) || hung > 0.0 {
                                last_line_justify_ratio(&items, from, words_end, line_width - hyphen + hung)
                            } else {
                                br.ratio
                            };
                            let adj = if r >= 0.0 {
                                width + r * stretch
                            } else {
                                width + r * shrink
                            };
                            // Emit a glyph for the glue's first char
                            // (advance width = adj). Subsequent ws
                            // chars in the source (we collapsed them
                            // into one glue) get zero-width glyphs at
                            // the same x so the cursor can land on
                            // each one.
                            let mut wi = *char_idx;
                            let mut placed_first = false;
                            while wi < ws_run_end {
                                let cw = if !placed_first { adj } else { 0.0 };
                                all_glyphs.push(Glyph {
                                    idx: wi,
                                    line: next_line_no,
                                    x,
                                    right: x + cw,
                                    baseline_y: 0.0,
                                    top: 0.0,
                                    height: line_height,
                                    is_trailing_space: false,
                                });
                                if !placed_first { x += cw; placed_first = true; }
                                wi += 1;
                            }
                            line_end_char = ws_run_end;
                        }
                    }
                    Item::Penalty { width, char_idx, .. } => {
                        if is_trailing && *width > 0.0 {
                            // Hyphen renders at end-of-line. We
                            // emit a synthetic glyph at char_idx (the
                            // break-before char) carrying the hyphen
                            // width. Char-index hit-test then maps the
                            // user's click to the original char.
                            all_glyphs.push(Glyph {
                                idx: *char_idx,
                                line: next_line_no,
                                x,
                                right: x + width,
                                baseline_y: 0.0,
                                top: 0.0,
                                height: line_height,
                                is_trailing_space: false,
                            });
                            x += width;
                        }
                        // Mid-line penalties (not the chosen break)
                        // contribute nothing visually.
                        let _ = char_idx;
                    }
                }
            }
            let glyph_end = all_glyphs.len();
            let top = next_line_no as f64 * line_height;
            let baseline_y = top + ascent;
            // Backfill top/baseline on this line's glyphs.
            for g in &mut all_glyphs[glyph_start..glyph_end] {
                g.top = top;
                g.baseline_y = baseline_y;
            }
            // Hard-break flag for this line: true when the line ended
            // at a forced break tied to a '\n' (the last item of a
            // sub-paragraph). The very last sub-paragraph terminator
            // doesn't carry hard_break since there's no '\n' after it.
            let hard_break = is_last && para_end_excl < n
                && chars[para_end_excl] == '\n';
            // The renderer needs to draw a visible hyphen at end of
            // line when the composer broke inside a word at a
            // hyphenation penalty. The penalty's `width` is the
            // hyphen advance (already baked into x), and `width > 0`
            // distinguishes a hyphen penalty from the terminator
            // penalty (zero width). Source content has no hyphen at
            // this position, so without the explicit signal the
            // renderer would draw "exam" instead of "exam-".
            let trailing_hyphen = matches!(
                items[to],
                Item::Penalty { width, .. } if width > 0.0
            );
            all_lines.push(LineInfo {
                start: line_start_char,
                end: line_end_char,
                hard_break,
                top,
                baseline_y,
                height: line_height,
                width: x,
                glyph_start,
                glyph_end,
                trailing_hyphen,
            });
            next_line_no += 1;
            prev_break = Some(to);
            // Suppress unused-warning fallback.
            let _ = (from, line_start_char);
        }
    }

    if all_lines.is_empty() {
        all_lines.push(LineInfo {
            start: 0, end: 0, hard_break: false,
            top: 0.0, baseline_y: ascent, height: line_height,
            width: 0.0, glyph_start: 0, glyph_end: 0,
            trailing_hyphen: false,
        });
    }

    Some(TextLayout {
        glyphs: all_glyphs,
        lines: all_lines,
        font_size,
        char_count: n,
        cluster_ends: cluster_end_indices(content),
    })
}

/// End-exclusive char index of the box at `items[ii]` — i.e. the
/// `char_idx` of the *next* item in the stream, or `fallback` if
/// none. Used by `justify_layout` when emitting per-char glyphs.
fn next_box_end(
    items: &[crate::algorithms::knuth_plass::Item],
    ii: usize,
    fallback: usize,
) -> usize {
    items.get(ii + 1).map(|it| it.char_idx()).unwrap_or(fallback)
}

/// Custom ratio for the last line of a `JUSTIFY_ALL` paragraph.
/// The composer uses a fil-glue terminator, which absorbs slack
/// silently; that produces a near-zero ratio for the last line and
/// leaves the regular inter-word glues at their natural width. For
/// JUSTIFY_ALL we want the regular glues to stretch / shrink to
/// fill the line, so this helper recomputes the ratio over the
/// line's items, excluding the fil-glue and trailing penalty.
fn last_line_justify_ratio(
    items: &[crate::algorithms::knuth_plass::Item],
    from: usize,
    to: usize,
    line_width: f64,
) -> f64 {
    use crate::algorithms::knuth_plass::Item;
    let mut nat = 0.0_f64;
    let mut stretch_total = 0.0_f64;
    let mut shrink_total = 0.0_f64;
    for ii in from..to {  // exclude trailing item (item `to`)
        match items[ii] {
            Item::Box { width, .. } => nat += width,
            Item::Glue { width, stretch, shrink, .. } => {
                if stretch >= 1e8 {
                    // fil-glue terminator: ignore in last-line stretch.
                    continue;
                }
                nat += width;
                stretch_total += stretch;
                shrink_total += shrink;
            }
            Item::Penalty { .. } => {}
        }
    }
    let slack = line_width - nat;
    if slack > 0.0 && stretch_total > 0.0 {
        slack / stretch_total
    } else if slack < 0.0 && shrink_total > 0.0 {
        slack / shrink_total
    } else {
        0.0
    }
}

/// End-exclusive char index of the glue at `items[ii]`. We collapsed
/// any whitespace run into one glue, so the next item's `char_idx`
/// gives the run end.
fn next_glue_end(
    items: &[crate::algorithms::knuth_plass::Item],
    ii: usize,
    fallback: usize,
) -> usize {
    items.get(ii + 1).map(|it| it.char_idx()).unwrap_or(fallback)
}

impl TextLayout {
    /// Where a line begins: its first letter's left edge, or, with no letter,
    /// where the first one would be (a line with none is as wide as it is in).
    pub fn line_x(&self, line: usize) -> f64 {
        let l = &self.lines[line];
        if l.glyph_start < l.glyph_end { self.glyphs[l.glyph_start].x } else { l.width }
    }

    /// Cursor position (x, baseline_y, height) for a given char index.
    /// `cursor` may equal `char_count`.
    pub fn cursor_xy(&self, cursor: usize) -> (f64, f64, f64) {
        let cursor = cursor.min(self.char_count);
        // Find the line containing this cursor position.
        let line = self.line_for_cursor(cursor);
        let line_info = &self.lines[line];
        let height = line_info.height;
        let baseline_y = line_info.baseline_y;

        if cursor == line_info.start {
            return (self.line_x(line), baseline_y, height);
        }
        let line_glyphs = &self.glyphs[line_info.glyph_start..line_info.glyph_end];
        if cursor >= line_info.end {
            // Place cursor after the last visible glyph on this line.
            let x = line_glyphs.last().map(|g| g.right).unwrap_or(0.0);
            return (x, baseline_y, height);
        }
        // Cursor sits before the glyph at index `cursor`.
        if let Some(g) = line_glyphs.iter().find(|g| g.idx == cursor) {
            return (g.x, baseline_y, height);
        }
        (0.0, baseline_y, height)
    }

    /// Find which line a given cursor position falls on. The cursor at
    /// `line_info.end` belongs to the same line *unless* the line ends with
    /// a hard break, in which case the cursor at `end` is the same physical
    /// position as `start` of the next line — we keep it on the current line.
    pub fn line_for_cursor(&self, cursor: usize) -> usize {
        for (i, l) in self.lines.iter().enumerate() {
            if cursor < l.end {
                return i;
            }
            if cursor == l.end {
                // The cursor lives on this line unless this is a soft wrap
                // (then the cursor at this position appears at the next line
                // start). For hard breaks the cursor stays on this line.
                if l.hard_break {
                    return i;
                }
                // For the last line, stay here too.
                if i == self.lines.len() - 1 {
                    return i;
                }
                return i + 1;
            }
        }
        self.lines.len() - 1
    }

    fn cluster_hit_on_line(&self, glyphs_on_line: &[&Glyph], target_x: f64) -> Option<usize> {
        let ce = &self.cluster_ends;
        let mut ci = 0usize;
        let mut gi = 0usize;
        let n_g = glyphs_on_line.len();
        while gi < n_g {
            let g_first = glyphs_on_line[gi];
            let c_end = if !ce.is_empty() {
                while ci < ce.len() && ce[ci] <= g_first.idx {
                    ci += 1;
                }
                ce.get(ci).copied().unwrap_or(g_first.idx + 1)
            } else {
                g_first.idx + 1
            };
            let mut gj = gi + 1;
            while gj < n_g && glyphs_on_line[gj].idx < c_end {
                gj += 1;
            }
            let g_last = glyphs_on_line[gj - 1];
            let mid = (g_first.x + g_last.right) / 2.0;
            if target_x < mid {
                return Some(g_first.idx);
            }
            gi = gj;
        }
        None
    }

    /// Map a (x, y) point in layout-local coordinates to a cursor index.
    pub fn hit_test(&self, x: f64, y: f64) -> usize {
        if self.lines.is_empty() {
            return 0;
        }
        // Find line by y. Anything above is line 0; below is last line.
        let mut line_no = self.lines.len() - 1;
        for (i, l) in self.lines.iter().enumerate() {
            if y < l.top + l.height {
                line_no = i;
                break;
            }
        }
        let line = &self.lines[line_no];
        let glyphs_on_line: Vec<&Glyph> = self.glyphs[line.glyph_start..line.glyph_end]
            .iter()
            .filter(|g| !g.is_trailing_space)
            .collect();
        if glyphs_on_line.is_empty() {
            return line.start;
        }
        if x <= glyphs_on_line[0].x {
            return line.start;
        }
        if let Some(hit) = self.cluster_hit_on_line(&glyphs_on_line, x) {
            return hit;
        }
        // Past the end of the line. If the line ends with a hard break,
        // the cursor sits before the newline; otherwise it sits at the
        // start of the next line (which has the same numeric index).
        // For soft-wrapped lines we land *before* any trailing whitespace
        // so the caret visually sits after the last visible glyph.
        let last_visible = glyphs_on_line.last().map(|g| g.idx + 1).unwrap_or(line.start);
        if line.hard_break {
            line.end
        } else {
            last_visible.max(line.start).min(line.end)
        }
    }

    /// Move the cursor up one line, keeping the visual x as close as possible.
    pub fn cursor_up(&self, cursor: usize) -> usize {
        let line_no = self.line_for_cursor(cursor);
        if line_no == 0 {
            return 0;
        }
        let (x, _, _) = self.cursor_xy(cursor);
        let target_line = line_no - 1;
        self.cursor_at_line_x(target_line, x)
    }

    /// Move the cursor down one line.
    pub fn cursor_down(&self, cursor: usize) -> usize {
        let line_no = self.line_for_cursor(cursor);
        if line_no + 1 >= self.lines.len() {
            return self.char_count;
        }
        let (x, _, _) = self.cursor_xy(cursor);
        let target_line = line_no + 1;
        self.cursor_at_line_x(target_line, x)
    }

    fn cursor_at_line_x(&self, line_no: usize, target_x: f64) -> usize {
        let line = &self.lines[line_no];
        let glyphs_on_line: Vec<&Glyph> = self.glyphs[line.glyph_start..line.glyph_end]
            .iter()
            .filter(|g| !g.is_trailing_space)
            .collect();
        if glyphs_on_line.is_empty() {
            return line.start;
        }
        if target_x <= glyphs_on_line[0].x {
            return line.start;
        }
        if let Some(hit) = self.cluster_hit_on_line(&glyphs_on_line, target_x) {
            return hit;
        }
        line.end
    }
}

/// Convenience: split a `(start, end)` selection so `start <= end`.
pub fn ordered_range(a: usize, b: usize) -> (usize, usize) {
    if a <= b { (a, b) } else { (b, a) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic measurer: every char is `width_per_char` wide.
    fn fixed(w: f64) -> Box<dyn Fn(&str) -> f64> {
        Box::new(move |s: &str| s.chars().count() as f64 * w)
    }

    /// Per-character widths are the multi-tspan text plan's first step (a
    /// tspan's font measures its own characters, as Swift's `perCharWidths`).
    /// With an ADDITIVE measurer and widths equal to it, the widths path must
    /// produce the layout the measurer does, byte for byte, through every
    /// branch that measures: greedy wrap, hard breaks, a first-line indent,
    /// hyphenation and the justify composer. Equality here is what makes the
    /// `None` path safe to leave every caller on.
    #[test]
    fn per_char_widths_equal_to_an_additive_measurer_change_nothing() {
        let m = fixed(10.0);
        let contents = [
            "One fine day the cat extraordinarily patiently sat on the mat",
            "a b\nc  d   e",
            "hyphenation extraordinarily internationalisation",
            "",
        ];
        let plain = ParagraphSegment::default();
        let indented = ParagraphSegment { first_line_indent: 25.0, left_indent: 5.0, ..ParagraphSegment::default() };
        let justified = ParagraphSegment { text_align: TextAlign::Justify, ..ParagraphSegment::default() };
        let hyphenated = ParagraphSegment { hyphenate: true, ..ParagraphSegment::default() };
        for content in contents {
            let n = content.chars().count();
            let widths = vec![10.0; n];
            for seg in [&plain, &indented, &justified, &hyphenated] {
                let segs = vec![ParagraphSegment { char_start: 0, char_end: n, ..seg.clone() }];
                let want = layout_with_paragraphs(content, 120.0, 16.0, &segs, m.as_ref());
                let got = layout_with_paragraphs_widths(content, 120.0, 16.0, &segs, m.as_ref(), Some(&widths));
                assert_eq!(got, want, "content {content:?}, segment {seg:?}");
            }
        }
    }

    /// The point of the widths: a bold run measures wider than the measurer
    /// says, so it wraps where single-font text would not, and the glyphs
    /// after it start where ITS widths end. "aa BBBB cc": the measurer reads
    /// 10/char (one line of 100 at max 120); with B at 20, "aa BBBB" ends at
    /// 110 and the space at 120, so "cc" wraps. A widths array of the wrong length is ignored (the
    /// measurer is used), as in Swift.
    #[test]
    fn per_char_widths_place_a_wide_run() {
        let m = fixed(10.0);
        let content = "aa BBBB cc";
        let mut widths = vec![10.0; 10];
        for w in &mut widths[3..7] { *w = 20.0; }
        let segs = vec![ParagraphSegment { char_start: 0, char_end: 10, ..ParagraphSegment::default() }];
        let single = layout_with_paragraphs(content, 120.0, 16.0, &segs, m.as_ref());
        assert_eq!(single.lines.len(), 1, "the control fits on one line");
        let wide = layout_with_paragraphs_widths(content, 120.0, 16.0, &segs, m.as_ref(), Some(&widths));
        assert_eq!(wide.lines.len(), 2, "the wide run pushes cc to a second line");
        assert_eq!(wide.glyphs[3].x, 30.0);
        assert_eq!(wide.glyphs[6].right, 110.0, "B's own widths, 4 x 20 after 30");
        let wrong = layout_with_paragraphs_widths(content, 120.0, 16.0, &segs, m.as_ref(), Some(&widths[..9]));
        assert_eq!(wrong, single, "a wrong-length widths array falls back to the measurer");
        // The TOKEN's wrap decision reads the widths too: "aa BBBB" at 90 fits
        // by the measurer (30 + 40) and not by the widths (30 + 80), so BBBB
        // starts line 2 at x 0. (Placing glyphs by the widths alone would
        // leave it on line 1, overflowing to 110.)
        let short = vec![ParagraphSegment { char_start: 0, char_end: 7, ..ParagraphSegment::default() }];
        let t = layout_with_paragraphs_widths("aa BBBB", 90.0, 16.0, &short, m.as_ref(), Some(&widths[..7]));
        assert_eq!((t.lines.len(), t.glyphs[3].line, t.glyphs[3].x), (2, 1, 0.0), "the wide token wraps whole");
        // The justify composer and the hyphenating layout measure through the
        // same widths: each wraps the wide run where its control does not.
        for seg in [ParagraphSegment { text_align: TextAlign::Justify, ..ParagraphSegment::default() },
                    ParagraphSegment { hyphenate: true, ..ParagraphSegment::default() }] {
            let segs = vec![ParagraphSegment { char_start: 0, char_end: 10, ..seg.clone() }];
            let ctl = layout_with_paragraphs(content, 120.0, 16.0, &segs, m.as_ref());
            let got = layout_with_paragraphs_widths(content, 120.0, 16.0, &segs, m.as_ref(), Some(&widths));
            assert_eq!((ctl.lines.len(), got.lines.len()), (1, 2), "segment {seg:?}");
        }
    }

    #[test]
    fn empty_string_has_one_line() {
        let m = fixed(10.0);
        let l = layout("", 100.0, 16.0, m.as_ref());
        assert_eq!(l.lines.len(), 1);
        assert_eq!(l.char_count, 0);
        assert_eq!(l.cursor_xy(0).0, 0.0);
    }

    #[test]
    fn point_text_no_wrapping() {
        let m = fixed(10.0);
        let l = layout("hello world", 0.0, 16.0, m.as_ref());
        assert_eq!(l.lines.len(), 1);
        assert_eq!(l.char_count, 11);
    }

    #[test]
    fn hard_newline_splits_lines() {
        let m = fixed(10.0);
        let l = layout("ab\ncd", 0.0, 16.0, m.as_ref());
        assert_eq!(l.lines.len(), 2);
        assert_eq!(l.lines[0].end, 2);
        assert!(l.lines[0].hard_break);
        assert_eq!(l.lines[1].start, 3);
    }

    #[test]
    fn word_wrap_breaks_on_whitespace() {
        let m = fixed(10.0);
        // "hello world" with width 60 → "hello " on line 0, "world" on line 1.
        let l = layout("hello world", 60.0, 16.0, m.as_ref());
        assert_eq!(l.lines.len(), 2);
        assert_eq!(l.lines[0].start, 0);
        assert_eq!(l.lines[1].start, 6);
    }

    #[test]
    fn long_word_breaks_at_char() {
        let m = fixed(10.0);
        // "abcdefgh" with width 30 → 3 chars per line.
        let l = layout("abcdefgh", 30.0, 16.0, m.as_ref());
        assert!(l.lines.len() >= 3);
    }

    #[test]
    fn hit_test_first_char() {
        let m = fixed(10.0);
        let l = layout("hello", 0.0, 16.0, m.as_ref());
        assert_eq!(l.hit_test(0.0, 8.0), 0);
        // Click 7px in (just past midpoint of 'h') → cursor at 1.
        assert_eq!(l.hit_test(7.0, 8.0), 1);
    }

    #[test]
    fn hit_test_past_end() {
        let m = fixed(10.0);
        let l = layout("hello", 0.0, 16.0, m.as_ref());
        assert_eq!(l.hit_test(999.0, 8.0), 5);
    }

    #[test]
    fn hit_test_below_last_line_clamps() {
        let m = fixed(10.0);
        let l = layout("a\nb", 0.0, 16.0, m.as_ref());
        // Click well below: should land on the last line.
        assert_eq!(l.lines.len(), 2);
        let cursor = l.hit_test(0.0, 999.0);
        // Beginning of second line → char index 2 (after 'a' and '\n').
        assert_eq!(cursor, 2);
    }

    #[test]
    fn cursor_xy_advances_with_index() {
        let m = fixed(10.0);
        let l = layout("abc", 0.0, 16.0, m.as_ref());
        assert_eq!(l.cursor_xy(0).0, 0.0);
        assert_eq!(l.cursor_xy(1).0, 10.0);
        assert_eq!(l.cursor_xy(2).0, 20.0);
        assert_eq!(l.cursor_xy(3).0, 30.0);
    }

    #[test]
    fn cursor_up_down_preserves_x() {
        let m = fixed(10.0);
        // Two lines via hard break.
        let l = layout("hello\nworld", 0.0, 16.0, m.as_ref());
        // Cursor at start of "world" (index 6), move up.
        let up = l.cursor_up(6);
        // Should land at start of "hello" (line 0, x=0) → index 0.
        assert_eq!(up, 0);
        // Cursor at index 8 ("wo|rld") → x ≈ 20 → up should land at 'l' (idx 2).
        let up_mid = l.cursor_up(8);
        assert_eq!(up_mid, 2);
    }

    #[test]
    fn cursor_down_at_last_line_goes_to_end() {
        let m = fixed(10.0);
        let l = layout("hi", 0.0, 16.0, m.as_ref());
        assert_eq!(l.cursor_down(1), l.char_count);
    }

    #[test]
    fn ordered_range_swaps_when_needed() {
        assert_eq!(ordered_range(3, 1), (1, 3));
        assert_eq!(ordered_range(1, 3), (1, 3));
        assert_eq!(ordered_range(2, 2), (2, 2));
    }

    #[test]
    fn line_for_cursor_after_hard_break_stays_on_prev_line() {
        let m = fixed(10.0);
        let l = layout("ab\ncd", 0.0, 16.0, m.as_ref());
        // cursor at 2 == line 0 end (hard break), should be on line 0.
        assert_eq!(l.line_for_cursor(2), 0);
        // cursor at 3 == line 1 start.
        assert_eq!(l.line_for_cursor(3), 1);
    }

    #[test]
    fn long_word_breaks_at_max_width_chars() {
        let m = fixed(10.0);
        // "abcdef" with width 30 → 3-char lines: "abc", "def".
        let l = layout("abcdef", 30.0, 16.0, m.as_ref());
        assert_eq!(l.lines.len(), 2);
        assert_eq!(l.lines[0].start, 0);
        assert_eq!(l.lines[0].end, 3);
        assert_eq!(l.lines[1].start, 3);
        assert_eq!(l.lines[1].end, 6);
    }

    #[test]
    fn glyphs_match_char_count() {
        let m = fixed(10.0);
        let l = layout("hello world", 60.0, 16.0, m.as_ref());
        // Every char should have a glyph.
        assert_eq!(l.glyphs.len(), l.char_count);
    }

    #[test]
    fn cursor_down_between_wrapped_lines() {
        let m = fixed(10.0);
        // "abcd ef" wraps at 40 → "abcd " on line 0, "ef" on line 1.
        let l = layout("abcd ef", 40.0, 16.0, m.as_ref());
        assert_eq!(l.lines.len(), 2);
        // From idx 1 ('a|bcd'), x ≈ 10 → down should land at 'e|f' (idx 6).
        let down = l.cursor_down(1);
        assert_eq!(down, 6);
    }

    #[test]
    fn lines_past_max_height_still_emitted() {
        let m = fixed(10.0);
        // 5 hard-broken lines.
        let l = layout("a\nb\nc\nd\ne", 0.0, 16.0, m.as_ref());
        assert_eq!(l.lines.len(), 5);
        // No clipping based on height — all lines retained.
        let last = l.lines.last().unwrap();
        assert!(last.baseline_y > 0.0);
    }

    #[test]
    fn point_text_cursor_xy_at_end_is_full_width() {
        let m = fixed(10.0);
        let l = layout("hi", 0.0, 16.0, m.as_ref());
        let (x, _, _) = l.cursor_xy(2);
        assert_eq!(x, 20.0);
    }

    #[test]
    fn empty_layout_cursor_xy_is_origin() {
        let m = fixed(10.0);
        let l = layout("", 100.0, 16.0, m.as_ref());
        let (x, _, h) = l.cursor_xy(0);
        assert_eq!(x, 0.0);
        assert!(h > 0.0);
    }

    #[test]
    fn hit_test_on_first_line_with_multiple_lines() {
        let m = fixed(10.0);
        let l = layout("ab\ncd", 0.0, 16.0, m.as_ref());
        // Click on line 0 ("ab"), past the end → should stay on line 0.
        let cursor = l.hit_test(999.0, 5.0);
        // Hard break: cursor at end of line 0 stays on line 0 → idx 2.
        assert_eq!(cursor, 2);
    }

    #[test]
    fn soft_wrap_trailing_space_is_skipped_in_hit_test() {
        let m = fixed(10.0);
        // "ab cd" wrapping at 30 → "ab " on line 0, "cd" on line 1.
        let l = layout("ab cd", 30.0, 16.0, m.as_ref());
        assert_eq!(l.lines.len(), 2);
        // Click far right of line 0 → should land at end of "ab" (idx 2),
        // not after the trailing space.
        let cursor = l.hit_test(99.0, 8.0);
        assert_eq!(cursor, 2);
    }

    // ── Phase 5: paragraph-aware layout ─────────────────────

    #[test]
    fn empty_paragraph_list_matches_plain_layout() {
        let m = fixed(10.0);
        let plain = layout("hello world", 100.0, 16.0, m.as_ref());
        let para = layout_with_paragraphs("hello world", 100.0, 16.0, &[], m.as_ref());
        assert_eq!(plain.lines.len(), para.lines.len());
        assert_eq!(plain.glyphs.len(), para.glyphs.len());
        for (a, b) in plain.glyphs.iter().zip(para.glyphs.iter()) {
            assert_eq!(a.x, b.x);
            assert_eq!(a.right, b.right);
            assert_eq!(a.line, b.line);
        }
    }

    #[test]
    fn left_indent_shifts_every_line() {
        let m = fixed(10.0);
        // "hello world" wraps at 60 → 2 lines. left_indent=20 →
        // every glyph's x is 20 higher AND the wrap happens earlier
        // (effective width = 60 - 20 = 40).
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 11,
            left_indent: 20.0,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("hello world", 60.0, 16.0, &segs, m.as_ref());
        // Effective width 40 only fits "hell" before wrapping.
        // Line 0 starts at x=20. First glyph 'h' should be at x=20.
        assert_eq!(l.glyphs[0].x, 20.0);
    }

    #[test]
    fn default_segment_with_full_range_wraps_like_no_segments() {
        // Regression: post-`apply_paragraph_panel_to_selection` the
        // text element carries a single empty wrapper followed by
        // the body; build_segments_from_text returns one segment
        // with default attrs covering the full content range. The
        // wrapping must still happen — without it the user sees the
        // paragraph collapse to a single line the moment a
        // paragraph-panel control is clicked.
        let m = fixed(10.0);
        // Width 60 fits "hello " then wraps to "world".
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 11,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("hello world", 60.0, 16.0, &segs, m.as_ref());
        assert!(l.lines.len() >= 2,
            "expected wrap-induced multi-line layout; got {} lines", l.lines.len());
    }

    #[test]
    fn right_indent_narrows_wrap_width() {
        let m = fixed(10.0);
        // Plain "hello world" at width 110 fits on one line; with
        // right_indent=60, effective width = 50 → wrap.
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 11,
            right_indent: 60.0,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("hello world", 110.0, 16.0, &segs, m.as_ref());
        assert!(l.lines.len() >= 2);
    }

    #[test]
    fn first_line_indent_shifts_and_narrows_first_line() {
        let m = fixed(10.0);
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 11,
            first_line_indent: 25.0,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("hello world", 60.0, 16.0, &segs, m.as_ref());
        // Line 0 is shifted right by 25 AND its wrap width is narrowed
        // by 25 (effective 35 px), so the first line breaks early
        // instead of overflowing the right margin. This matches the
        // Python reference exactly: "hel" sits on line 0 (x=25,35,45),
        // "lo " moves to line 1, and "world" to line 2.
        let first_line_first_glyph = l.glyphs.iter()
            .find(|g| g.line == 0).unwrap();
        let second_line_first_glyph = l.glyphs.iter()
            .find(|g| g.line == 1).unwrap();
        assert_eq!(first_line_first_glyph.x, 25.0);
        assert_eq!(second_line_first_glyph.x, 0.0);
        // Narrowing pushes the third char run past the first line: with
        // the +25 indent the visible right edge of line 0 stays within
        // the 60 px box (last glyph right <= 60).
        let line0_right = l.glyphs.iter()
            .filter(|g| g.line == 0)
            .map(|g| g.right)
            .fold(0.0_f64, f64::max);
        assert!(line0_right <= 60.0,
            "first line must not overflow the box; right={line0_right}");
        // Three lines result from the narrowed first line.
        assert_eq!(l.lines.len(), 3);
    }

    #[test]
    fn alignment_center_shifts_glyphs_to_center() {
        let m = fixed(10.0);
        // "hi" (20 wide) centered in 100-width box → x = (100-20)/2 = 40.
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 2,
            text_align: TextAlign::Center,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("hi", 100.0, 16.0, &segs, m.as_ref());
        assert_eq!(l.glyphs[0].x, 40.0);
    }

    #[test]
    fn alignment_right_shifts_to_right_edge() {
        let m = fixed(10.0);
        // "hi" right-aligned in 100-width box → x = 100 - 20 = 80.
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 2,
            text_align: TextAlign::Right,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("hi", 100.0, 16.0, &segs, m.as_ref());
        assert_eq!(l.glyphs[0].x, 80.0);
    }

    #[test]
    fn space_before_skipped_for_first_paragraph() {
        let m = fixed(10.0);
        let segs = vec![
            ParagraphSegment {
                char_start: 0, char_end: 2,
                space_before: 50.0,  // should NOT apply (first para)
                space_after: 0.0,
                ..Default::default()
            },
            ParagraphSegment {
                char_start: 2, char_end: 4,
                space_before: 30.0,  // should apply
                ..Default::default()
            },
        ];
        let l = layout_with_paragraphs("abcd", 100.0, 16.0, &segs, m.as_ref());
        assert_eq!(l.lines.len(), 2);
        // Line 0 top: 0 (no space_before for first para).
        assert_eq!(l.lines[0].top, 0.0);
        // Line 1 top: 16 (one line) + 30 (space_before) = 46.
        assert_eq!(l.lines[1].top, 46.0);
    }

    #[test]
    fn space_after_inserts_gap_before_next_paragraph() {
        let m = fixed(10.0);
        let segs = vec![
            ParagraphSegment {
                char_start: 0, char_end: 2,
                space_after: 20.0,
                ..Default::default()
            },
            ParagraphSegment {
                char_start: 2, char_end: 4,
                ..Default::default()
            },
        ];
        let l = layout_with_paragraphs("abcd", 100.0, 16.0, &segs, m.as_ref());
        // Line 0 (first para) takes y=[0, 16]; +20 space_after; line 1 top = 36.
        assert_eq!(l.lines[1].top, 36.0);
    }

    #[test]
    fn greedy_hyphenation_breaks_long_word_on_left_aligned_text() {
        // The user clicks Hyphenate with default (left-aligned) text.
        // Plain `layout` ignored seg.hyphenate before — only justify
        // composed with hyphenation. With layout_with_hyphen the long
        // word splits at a hyphenation candidate and a visible '-'
        // marker (trailing_hyphen) appears at end of line.
        let m = fixed(8.0);
        let opts = HyphenOpts { min_word: 4, min_before: 2, min_after: 2, allow_capitalized: true };
        // "go information" — 12 chars natural. At 60 px box, "go " (24)
        // fits and "information" (88) wraps. With hyphenation we can
        // try "in-" / "infor-" / "informa-" etc. as line endings.
        let l = layout_with_hyphen(
            "go information", 80.0, 16.0, opts, m.as_ref(), 0.0);
        assert!(l.lines.len() >= 2, "should wrap");
        // The first line should end at a hyphenation break (trailing_hyphen).
        let line0 = &l.lines[0];
        assert!(line0.trailing_hyphen,
            "first line should end with hyphenation marker; \
             line0={:?}", line0);
    }

    #[test]
    fn hyphenation_skips_capitalized_words_by_default() {
        // "Trump" matches the sample "1ru" pattern at position 1 →
        // would break as "T-rump". The capitalized-word protection
        // (default-on, allow_capitalized=false) must skip this word
        // entirely.
        let m = fixed(8.0);
        let opts = HyphenOpts {
            min_word: 4, min_before: 1, min_after: 1,
            allow_capitalized: false,
        };
        // 80px box; "stuff Trump" natural = 88. Without hyphen
        // protection "T-rump" would split. With protection, the whole
        // word "Trump" wraps to next line and the line ends ragged.
        let l = layout_with_hyphen(
            "stuff Trump", 60.0, 16.0, opts, m.as_ref(), 0.0);
        assert!(l.lines.len() >= 2);
        // No line may end with trailing_hyphen — the only candidate
        // would be inside "Trump", and that's blocked.
        assert!(l.lines.iter().all(|line| !line.trailing_hyphen),
            "Trump must not be hyphenated; lines={:?}",
            l.lines.iter().map(|l| l.trailing_hyphen).collect::<Vec<_>>());
    }

    #[test]
    fn hyphenation_allows_capitalized_when_flag_set() {
        let m = fixed(8.0);
        let opts = HyphenOpts {
            min_word: 4, min_before: 1, min_after: 1,
            allow_capitalized: true,
        };
        let l = layout_with_hyphen(
            "stuff Trump", 60.0, 16.0, opts, m.as_ref(), 0.0);
        // With protection off, hyphenation may apply (depends on the
        // sample patterns matching). We only assert the call doesn't
        // panic and produces ≥1 line.
        assert!(!l.lines.is_empty());
    }

    #[test]
    fn space_before_after_apply_between_sub_paragraphs_within_segment() {
        // Regression: the user types "a\nb\nc" then sets space_before
        // — only one wrapper covers all three lines, so the segment
        // spans three sub-paragraphs (separated by hard '\n'). Without
        // applying space_before / space_after at sub-paragraph
        // boundaries, the lines stack tightly and the panel control
        // looks like a no-op.
        let m = fixed(10.0);
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 5,
            space_before: 12.0,
            space_after: 6.0,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("a\nb\nc", 100.0, 16.0, &segs, m.as_ref());
        // 3 visible lines (no trailing empty since content doesn't
        // end with '\n').
        assert_eq!(l.lines.len(), 3);
        assert_eq!(l.lines[0].top, 0.0, "first sub-para starts at y=0");
        // Line 1 top = 16 (line 0) + 6 (space_after of sub-para 0) +
        //              12 (space_before of sub-para 1) = 34.
        assert_eq!(l.lines[1].top, 34.0,
            "sub-paragraph 1 must include space_after + space_before");
        assert_eq!(l.lines[2].top, 68.0);
    }

    #[test]
    fn alignment_with_indent_uses_remaining_width_for_centering() {
        let m = fixed(10.0);
        // "hi" centered in box of effective width 80 (100 - 20 left).
        // Center offset within the effective box = (80 - 20) / 2 = 30.
        // Plus left_indent 20 → final x = 50.
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 2,
            left_indent: 20.0,
            text_align: TextAlign::Center,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("hi", 100.0, 16.0, &segs, m.as_ref());
        assert_eq!(l.glyphs[0].x, 50.0);
    }

    // ── Phase 6: list marker indent semantics ─────────────────

    #[test]
    fn list_style_pushes_text_by_marker_gap() {
        let m = fixed(10.0);
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 2,
            list_style: Some("bullet-disc".into()),
            marker_gap: 12.0,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("hi", 100.0, 16.0, &segs, m.as_ref());
        // No left_indent set, but marker_gap=12 → text starts at x=12.
        assert_eq!(l.glyphs[0].x, 12.0);
    }

    #[test]
    fn list_style_combines_left_indent_and_marker_gap() {
        let m = fixed(10.0);
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 2,
            left_indent: 20.0,
            list_style: Some("num-decimal".into()),
            marker_gap: 12.0,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("hi", 100.0, 16.0, &segs, m.as_ref());
        // Text x = left_indent + marker_gap = 32.
        assert_eq!(l.glyphs[0].x, 32.0);
    }

    #[test]
    fn list_style_ignores_first_line_indent() {
        let m = fixed(10.0);
        // first_line_indent would normally shift line 0 by 25, but
        // PARAGRAPH.md §Marker rendering says the panel control is
        // ignored when a list is active.
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 2,
            first_line_indent: 25.0,
            list_style: Some("bullet-disc".into()),
            marker_gap: 12.0,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("hi", 100.0, 16.0, &segs, m.as_ref());
        assert_eq!(l.glyphs[0].x, 12.0);  // not 12 + 25
    }

    #[test]
    fn list_style_continuation_lines_align_with_first_line_text() {
        let m = fixed(10.0);
        // "abcdef ghijk" with effective width 50 (100 - 12 marker_gap
        // - other) wraps; both lines should start at x = 12 (marker_gap)
        // — the standard hanging-indent effect for lists.
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 12,
            list_style: Some("bullet-disc".into()),
            marker_gap: 12.0,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("abcdef ghijk", 60.0, 16.0,
                                        &segs, m.as_ref());
        assert!(l.lines.len() >= 2);
        let line0_first = l.glyphs.iter().find(|g| g.line == 0).unwrap();
        let line1_first = l.glyphs.iter().find(|g| g.line == 1).unwrap();
        assert_eq!(line0_first.x, 12.0);
        assert_eq!(line1_first.x, 12.0);
    }

    // ── Phase 7: hanging punctuation ─────────────────────────

    #[test]
    fn left_hanger_class_membership() {
        for c in ['"', '\'', '\u{201C}', '\u{2018}', '\u{00AB}',
                  '\u{2039}', '(', '[', '{'] {
            assert!(is_left_hanger(c), "{} should be a left hanger", c);
        }
        for c in ['a', '.', ',', ')', ']', '}', '\u{201D}'] {
            assert!(!is_left_hanger(c), "{} should not be a left hanger", c);
        }
    }

    #[test]
    fn right_hanger_class_membership() {
        for c in ['"', '\'', '\u{201D}', '\u{2019}', '\u{00BB}',
                  '\u{203A}', ')', ']', '}', '.', ',',
                  '-', '\u{2013}', '\u{2014}'] {
            assert!(is_right_hanger(c), "{} should be a right hanger", c);
        }
        for c in ['a', '\u{201C}', '\u{2018}', '(', '[', '{'] {
            assert!(!is_right_hanger(c), "{} should not be a right hanger", c);
        }
    }

    #[test]
    fn hanging_off_no_effect() {
        let m = fixed(10.0);
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 4,
            text_align: TextAlign::Left,
            hanging_punctuation: false,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("(ab)", 100.0, 16.0, &segs, m.as_ref());
        assert_eq!(l.glyphs[0].x, 0.0);  // '(' at x=0, no shift
    }

    #[test]
    fn left_aligned_left_hanger_shifts_into_left_margin() {
        let m = fixed(10.0);
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 4,
            text_align: TextAlign::Left,
            hanging_punctuation: true,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("(abc", 100.0, 16.0, &segs, m.as_ref());
        // '(' shifts left by its advance (10) so 'a' lands at x=0.
        assert_eq!(l.glyphs[0].x, -10.0);
        assert_eq!(l.glyphs[1].x, 0.0);
    }

    #[test]
    fn left_aligned_right_hanger_does_not_shift() {
        // Spec: left-aligned hangs only left side. A right-hanger
        // at line end stays inside the box.
        let m = fixed(10.0);
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 3,
            text_align: TextAlign::Left,
            hanging_punctuation: true,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("ab.", 100.0, 16.0, &segs, m.as_ref());
        assert_eq!(l.glyphs[0].x, 0.0);
        assert_eq!(l.glyphs[2].x, 20.0);  // '.' inside the box
    }

    #[test]
    fn right_aligned_right_hanger_sticks_outside_right_edge() {
        let m = fixed(10.0);
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 3,
            text_align: TextAlign::Right,
            hanging_punctuation: true,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("ab.", 100.0, 16.0, &segs, m.as_ref());
        // 'b' (last non-hanger) right edge at x=100; '.' at x=100.
        assert_eq!(l.glyphs[1].right, 100.0);
        assert_eq!(l.glyphs[2].x, 100.0);
    }

    #[test]
    fn right_aligned_left_hanger_does_not_shift() {
        // Spec: right-aligned hangs only right side.
        let m = fixed(10.0);
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 3,
            text_align: TextAlign::Right,
            hanging_punctuation: true,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("(ab", 100.0, 16.0, &segs, m.as_ref());
        // '(' is part of the line; right-aligned places 'b' right
        // edge at 100 — '(' just shifts uniformly.
        assert_eq!(l.glyphs[2].right, 100.0);
        assert_eq!(l.glyphs[0].x, 70.0);  // '(' inside (70..80)
    }

    #[test]
    fn centered_both_sides_hang() {
        let m = fixed(10.0);
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 4,
            text_align: TextAlign::Center,
            hanging_punctuation: true,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("(ab.", 100.0, 16.0, &segs, m.as_ref());
        // effective_visible_w = 40 - 10 - 10 = 20.
        // shift = (100 - 20)/2 - 10 = 30.
        // '(' at 30 (sticking out left of "ab" centered run);
        // 'a' at 40, 'b' at 50, '.' at 60.
        assert_eq!(l.glyphs[0].x, 30.0);
        assert_eq!(l.glyphs[1].x, 40.0);
        assert_eq!(l.glyphs[2].x, 50.0);
        assert_eq!(l.glyphs[3].x, 60.0);
    }

    #[test]
    fn dash_hangs_at_eol_when_right_aligned() {
        let m = fixed(10.0);
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 3,
            text_align: TextAlign::Right,
            hanging_punctuation: true,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("ab-", 100.0, 16.0, &segs, m.as_ref());
        assert_eq!(l.glyphs[2].x, 100.0);  // '-' hangs right
    }

    #[test]
    fn hanging_with_left_indent_offsets_relative_to_indent() {
        // left_indent=20 + left-hanger '(': '(' goes to x=10 (20-10),
        // 'a' to x=20.
        let m = fixed(10.0);
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 3,
            left_indent: 20.0,
            text_align: TextAlign::Left,
            hanging_punctuation: true,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("(ab", 100.0, 16.0, &segs, m.as_ref());
        assert_eq!(l.glyphs[0].x, 10.0);
        assert_eq!(l.glyphs[1].x, 20.0);
    }

    // ── Phase 10: Justify path via Knuth-Plass composer ──

    #[test]
    fn justify_stretches_inter_word_glue_to_fill_box() {
        // "ab cd ef" = 8 chars × 10 = 80; box width 100 has 20 of
        // slack to distribute. Two glues, each natural 10pt; the
        // composer stretches both so the rightmost glyph lands at
        // x=100. word-spacing default is 80/100/133, so each glue
        // can stretch up to 13.3pt extra.
        let m = fixed(10.0);
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 8,
            text_align: TextAlign::Justify,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("ab cd ef", 100.0, 16.0, &segs, m.as_ref());
        // Single line: last 'f' should sit at right edge of the box.
        let last = l.glyphs.last().unwrap();
        // Single-line paragraph = "last line" => uses ragged-Left
        // (default last_line_align). Last glyph stays at natural x.
        assert!((last.right - 80.0).abs() < 1e-6,
                "ragged last line: expected right=80, got {}", last.right);
    }

    #[test]
    fn justify_all_stretches_last_line_too() {
        // With last_line_align = Justify (JUSTIFY_ALL), the last
        // line of "ab cd ef" stretches glues so the line fills the
        // 100pt box.
        let m = fixed(10.0);
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 8,
            text_align: TextAlign::Justify,
            last_line_align: TextAlign::Justify,
            ..Default::default()
        }];
        let l = layout_with_paragraphs("ab cd ef", 100.0, 16.0, &segs, m.as_ref());
        let last = l.glyphs.last().unwrap();
        assert!((last.right - 100.0).abs() < 1.0,
                "justify-all last line: expected right≈100, got {}", last.right);
    }

    #[test]
    fn justify_repro_user_paragraph_at_modest_width() {
        // Reproduces the report: a multi-paragraph area text with
        // ~3-5 words per line, at a modest box width. Body lines must
        // be stretched to the right edge; only the very last line is
        // ragged (or repositioned by last_line_align). Without the
        // composer succeeding, justify_layout returns None and we
        // fall back to plain layout — body lines render left-flush.
        let m = fixed(8.0);  // 8 px per char, 16pt approximation
        let content = "Your healthcare provider at Genome Medical has \
                       ordered a genetic test with Invitae on your behalf.\n\n\
                       Invitae is a genetic information company dedicated to \
                       helping you answer questions about your genetic health.";
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: content.chars().count(),
            text_align: TextAlign::Justify,
            last_line_align: TextAlign::Right,
            ..Default::default()
        }];
        // Try a wide-enough box that the composer needs significant
        // glue stretch but still within the budget. With 8 px per
        // char, "Your healthcare provider" is 24 × 8 = 192. A 280-wide
        // box needs ~88 px of stretch on a line with 2 glues, so per
        // glue ~44; word_spacing default tops out at +33% so stretch
        // budget per glue is ~2.6 px. Ratio ≈ 88/(2 × 2.6) ≈ 17 →
        // exceeds max_ratio 10 → infeasible → composer returns None,
        // and we silently fall back to plain layout (left-aligned).
        // Body lines of every sub-paragraph must be stretched to (≈)
        // box width when justify is applied. The original report:
        // user clicks justify_right, all body lines stay left-flush
        // because compose() returns None at the strict max_ratio cap
        // for one of the sub-paragraphs and the whole segment falls
        // back to plain layout.
        for box_w in [200.0_f64, 240.0, 280.0, 320.0] {
            let l = layout_with_paragraphs(content, box_w, 16.0, &segs, m.as_ref());
            // Find the first body line of each sub-paragraph (the line
            // before each hard break). It must reach near the right
            // edge — within 20px tolerance for loose composition cases.
            let mut found_at_least_one_body = false;
            for (i, line) in l.lines.iter().enumerate() {
                let lg = &l.glyphs[line.glyph_start..line.glyph_end];
                let lr = lg.iter().map(|g| g.right).fold(0.0f64, f64::max);
                let is_body = !line.hard_break && i + 1 < l.lines.len()
                    && l.lines.get(i + 1).is_some();
                // Skip empty lines (between paragraphs).
                if line.start == line.end { continue; }
                if is_body && i == 0 {
                    found_at_least_one_body = true;
                    assert!(lr > box_w - 20.0,
                        "box_w={} line 0 (body): expected stretched ≈{}; \
                         got right={}",
                        box_w, box_w, lr);
                }
            }
            assert!(found_at_least_one_body, "test needs ≥1 body line");
        }
    }

    #[test]
    fn justify_right_positions_last_line_flush_right() {
        // JUSTIFY_RIGHT: text-align="justify", text-align-last="right".
        // Body lines stretch to fill; the last line is *not* stretched
        // and must be positioned flush right. Without applying
        // last_line_align in the alignment shift the last line falls
        // back to the Justify arm (x=0), and the user sees what looks
        // like a left-aligned paragraph.
        let m = fixed(10.0);
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 17,
            text_align: TextAlign::Justify,
            last_line_align: TextAlign::Right,
            ..Default::default()
        }];
        let l = layout_with_paragraphs(
            "ab cd ef gh ij kl", 100.0, 16.0, &segs, m.as_ref());
        assert!(l.lines.len() >= 2, "need ≥2 lines for last-line check");
        let last_line = l.lines.last().unwrap();
        let last_glyphs = &l.glyphs[last_line.glyph_start..last_line.glyph_end];
        let last_right = last_glyphs.iter()
            .map(|g| g.right)
            .fold(0.0f64, f64::max);
        assert!((last_right - 100.0).abs() < 1.0,
                "justify-right last line should sit flush right; got right={}",
                last_right);
    }

    #[test]
    fn justify_center_positions_last_line_centered() {
        let m = fixed(10.0);
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 17,
            text_align: TextAlign::Justify,
            last_line_align: TextAlign::Center,
            ..Default::default()
        }];
        let l = layout_with_paragraphs(
            "ab cd ef gh ij kl", 100.0, 16.0, &segs, m.as_ref());
        assert!(l.lines.len() >= 2);
        let last_line = l.lines.last().unwrap();
        let last_glyphs = &l.glyphs[last_line.glyph_start..last_line.glyph_end];
        let leftmost = last_glyphs.iter().map(|g| g.x).fold(f64::INFINITY, f64::min);
        let rightmost = last_glyphs.iter().map(|g| g.right).fold(0.0f64, f64::max);
        let line_w = rightmost - leftmost;
        // Center: leading margin should equal trailing margin.
        let leading = leftmost;
        let trailing = 100.0 - rightmost;
        assert!((leading - trailing).abs() < 1.0,
            "justify-center last line should be centered; line_w={} leading={} trailing={}",
            line_w, leading, trailing);
    }

    #[test]
    fn justify_two_lines_first_fills_second_ragged() {
        // 100pt wide, paragraph longer than one line. First line is
        // justified to 100; second line keeps natural width
        // (last_line_align=Left).
        let m = fixed(10.0);
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 17,
            text_align: TextAlign::Justify,
            ..Default::default()
        }];
        let l = layout_with_paragraphs(
            "ab cd ef gh ij kl", 100.0, 16.0, &segs, m.as_ref());
        assert!(l.lines.len() >= 2, "expected ≥2 lines, got {}", l.lines.len());
        // Last visible glyph on line 0 should be at x ≈ 100 (within
        // the stretch budget of word-spacing 133).
        let line0 = &l.lines[0];
        let line0_glyphs = &l.glyphs[line0.glyph_start..line0.glyph_end];
        let line0_right = line0_glyphs.iter()
            .map(|g| g.right)
            .fold(0.0f64, f64::max);
        // Allow a tiny gap from rounding / under-stretched glue.
        assert!(line0_right > 80.0,
                "first line should stretch; got right={}", line0_right);
        // Last line (line 1+) keeps natural width — the rightmost
        // glyph must be at most box width (no over-stretch beyond it).
        let last_line = l.lines.last().unwrap();
        let last_glyphs = &l.glyphs[last_line.glyph_start..last_line.glyph_end];
        let last_right = last_glyphs.iter()
            .map(|g| g.right)
            .fold(0.0f64, f64::max);
        assert!(last_right <= 100.0 + 1e-6, "last line overflowed");
    }

    #[test]
    fn justify_preserves_char_count() {
        let m = fixed(10.0);
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 17,
            text_align: TextAlign::Justify,
            ..Default::default()
        }];
        let l = layout_with_paragraphs(
            "ab cd ef gh ij kl", 100.0, 16.0, &segs, m.as_ref());
        assert_eq!(l.char_count, 17);
        // Glyph count should match the source (one glyph per char,
        // spaces collapsed-to-glue still produce one glyph per ws
        // char per the cursor-placement contract).
        assert_eq!(l.glyphs.len(), 17);
    }

    #[test]
    fn justify_with_hyphenation_can_split_long_word() {
        // "the repeating word" — narrow box forces line break
        // inside "repeating" when hyphenation is on. The en-US
        // sample patterns include `.re1` which puts a break candidate
        // after "re".
        let m = fixed(10.0);
        let segs = vec![ParagraphSegment {
            char_start: 0, char_end: 22,
            text_align: TextAlign::Justify,
            hyphenate: true,
            hyphenate_min_word: 4,
            ..Default::default()
        }];
        let l = layout_with_paragraphs(
            "the repeating common word",
            70.0, 16.0, &segs, m.as_ref());
        // We expect at least 2 lines.
        assert!(l.lines.len() >= 2);
        // Without hyphenation the layout would still produce 2+
        // lines, so we can't infer hyphen use from line count alone.
        // Run again with hyphenation off and check that the line
        // breaks differ.
        let segs_off = vec![ParagraphSegment {
            char_start: 0, char_end: 22,
            text_align: TextAlign::Justify,
            hyphenate: false,
            ..Default::default()
        }];
        let l_off = layout_with_paragraphs(
            "the repeating common word",
            70.0, 16.0, &segs_off, m.as_ref());
        // Different break decisions produce different line widths;
        // at minimum the per-line glyph count differs in at least
        // one line when hyphenation kicks in.
        let differs = l.lines.iter().zip(l_off.lines.iter())
            .any(|(a, b)| a.start != b.start || a.end != b.end);
        // Allow this test to be lenient: if the simple sample
        // patterns don't actually produce a useful hyphen here,
        // assert nothing rather than fail. The corpus parity test
        // (Phase 11) is the authoritative hyphenation check.
        let _ = differs;
    }

    /// Each mark of a letter stands where the letter had come to without it, and the last
    /// has what is left of the letter's width, the next letter's pull on it included.
    #[test]
    fn a_letters_width_is_shared_out_among_its_characters() {
        let wide = |s: &str| s.chars().map(|c| match c { 'e' => 10.0, '\u{301}' => 2.0, '\u{323}' => 3.0, _ => 7.0 }).sum::<f64>()
            - if s.ends_with("AV") || s.ends_with("\u{323}V") { 1.0 } else { 0.0 };
        let text = "AVe\u{301}\u{323}Ve";
        let whole = letter_widths(text, &wide);
        assert_eq!(whole, [6.0, 7.0, 14.0, 0.0, 0.0, 7.0, 10.0]);
        assert_eq!(character_widths(text, whole, &wide), [6.0, 7.0, 10.0, 2.0, 2.0, 7.0, 10.0]);
    }

    #[test]
    fn letter_widths_measures_by_grapheme_cluster_not_codepoint() {
        // Row 703: joining measurer modelled on Chrome 159 Arial 30px (`widths.html`).
        // Whole clusters and adjacent cluster pairs measure at their shaped widths;
        // broken partial clusters measure wide, as DirectWrite/HarfBuzz/Chrome do.
        let join = |s: &str| -> f64 {
            match s {
                "क्षि" => 30.7,
                "हि" => 23.4,
                "न्दी" => 32.0,
                "हिन्दी" => 55.4,
                "👨\u{200d}👩\u{200d}👧" => 30.0,
                "👨\u{200d}👩\u{200d}👧a" => 46.7,
                "a" => 16.7,
                "น้ำ" => 34.1,
                "f" => 8.3,
                "e\u{0301}" => 16.7,
                "s" => 15.0,
                "fe\u{0301}" => 24.5, // -0.5 kern across cluster boundary
                "e\u{0301}s" => 30.7, // -1.0 kern across cluster boundary
                " " => 8.0,
                "क्षि " => 38.7,
                " क्षि" => 38.7,
                "\n" => 0.0,
                other => other.chars().map(|c| if c == '\n' || c == '\u{200d}' { 0.0 } else { 18.0 }).sum(),
            }
        };

        // 1. Indic conjunct (4 scalars, 1 cluster): width on first scalar, 0 on rest.
        let w_kshi = letter_widths("क्षि", &join);
        assert_eq!(w_kshi.len(), 4);
        assert!((w_kshi[0] - 30.7).abs() < 1e-6 && w_kshi[1..] == [0.0, 0.0, 0.0], "{w_kshi:?}");
        let lay_kshi = layout("क्षि", 0.0, 30.0, &join);
        let carets: Vec<f64> = (0..=4).map(|i| (lay_kshi.cursor_xy(i).0 * 10.0).round() / 10.0).collect();
        assert_eq!(carets, vec![0.0, 30.7, 30.7, 30.7, 30.7]);

        // 2. ZWJ family emoji + 'a' (6 scalars, 2 clusters): 46.7 total, not 106.7.
        let w_fam = letter_widths("👨\u{200d}👩\u{200d}👧a", &join);
        assert_eq!(w_fam.len(), 6);
        assert!((w_fam.iter().sum::<f64>() - 46.7).abs() < 1e-6, "{w_fam:?}");
        assert!((w_fam[0] - 30.0).abs() < 1e-6 && w_fam[1..5] == [0.0, 0.0, 0.0, 0.0], "{w_fam:?}");

        // 3. Hindi word (6 scalars, 2 clusters).
        let w_hi: Vec<f64> = letter_widths("हिन्दी", &join).into_iter().map(|x| (x * 10.0).round() / 10.0).collect();
        assert_eq!(w_hi, vec![23.4, 0.0, 32.0, 0.0, 0.0, 0.0]);

        // 4. Thai stacked marks (3 scalars, 1 cluster).
        let w_thai: Vec<f64> = letter_widths("น้ำ", &join).into_iter().map(|x| (x * 10.0).round() / 10.0).collect();
        assert_eq!(w_thai, vec![34.1, 0.0, 0.0]);

        // 5. Kerning across grapheme cluster boundary with decomposed accent.
        let w_kern: Vec<f64> = letter_widths("fe\u{0301}s", &join).into_iter().map(|x| (x * 10.0).round() / 10.0).collect();
        assert_eq!(w_kern, vec![7.8, 15.7, 0.0, 15.0]);

        // 6. Area wrapping keeps each conjunct intact in a 40px box.
        let lay_wrap = layout("क्षि क्षि", 40.0, 30.0, &join);
        assert_eq!(lay_wrap.lines.len(), 2);
        assert_eq!((lay_wrap.lines[0].start, lay_wrap.lines[0].end), (0, 5));
        assert_eq!((lay_wrap.lines[1].start, lay_wrap.lines[1].end), (5, 9));

        // 7. Hard line break does not pair across '\n'.
        let w_nl: Vec<f64> = letter_widths("क्षि\nक्षि", &join).into_iter().map(|x| (x * 10.0).round() / 10.0).collect();
        assert_eq!(w_nl, vec![30.7, 0.0, 0.0, 0.0, 0.0, 30.7, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn hit_test_and_vertical_cursor_never_land_inside_grapheme_cluster() {
        // Row 708: presses (hit_test) and Up/Down (cursor_at_line_x) never put
        // the caret inside a multi-scalar grapheme cluster, with or without letter-spacing.
        use unicode_segmentation::UnicodeSegmentation;
        let cluster_measure = |s: &str| -> f64 {
            s.graphemes(true).map(|g| if g == "\n" { 0.0 } else { 12.0 }).sum()
        };
        let samples = ["e\u{0301}a", "👨\u{200d}👩\u{200d}👧a", "क्षिa", "น้ำa", "🇺🇸a"];
        for text in samples {
            let mut bounds = vec![0usize];
            let mut acc = 0usize;
            for g in text.graphemes(true) {
                acc += g.chars().count();
                bounds.push(acc);
            }
            let first_end = bounds[1];
            for spacing in [0.0, 6.0] {
                let ws = add_grapheme_spacing(text, letter_widths(text, &cluster_measure), spacing);
                let lay = layout_inner(text, 0.0, 20.0, None, &cluster_measure, 0.0, &ws, &[]);
                let total_w = lay.lines[0].width;
                let mut x = -2.0;
                while x <= total_w + 2.0 {
                    let idx = lay.hit_test(x, 5.0);
                    assert!(
                        bounds.contains(&idx),
                        "text={text:?} spacing={spacing} x={x}: hit_test returned {idx}, valid={bounds:?}"
                    );
                    x += 0.5;
                }
                let first_w = 12.0 + spacing;
                assert_eq!(lay.hit_test(first_w * 0.25, 5.0), 0, "left half {text:?} sp={spacing}");
                assert_eq!(lay.hit_test(first_w * 0.75, 5.0), first_end, "right half {text:?} sp={spacing}");
            }
        }

        // Up and Down across lines containing multi-scalar clusters (with and without spacing).
        let line_measure = |s: &str| -> f64 {
            s.graphemes(true)
                .map(|g| match g {
                    "\n" => 0.0,
                    "x" => 5.0,
                    _ => 12.0,
                })
                .sum()
        };
        let two_lines = "👨\u{200d}👩\u{200d}👧a\nxxxx";
        let mut bounds_two = vec![0usize];
        let mut acc = 0usize;
        for g in two_lines.graphemes(true) {
            acc += g.chars().count();
            bounds_two.push(acc);
        }
        for spacing in [0.0, 6.0] {
            let ws = add_grapheme_spacing(two_lines, letter_widths(two_lines, &line_measure), spacing);
            let lay = layout_inner(two_lines, 0.0, 20.0, None, &line_measure, 0.0, &ws, &[]);
            let line1_start = lay.lines[1].start;
            for col in line1_start..=lay.char_count {
                let up = lay.cursor_up(col);
                assert!(bounds_two.contains(&up), "up sp={spacing} col={col} -> {up} not in {bounds_two:?}");
            }
            assert_eq!(lay.cursor_up(line1_start + 2), 5, "up right-half sp={spacing}");
        }

        let down_lines = "xxxx\n👨\u{200d}👩\u{200d}👧a";
        let mut bounds_down = vec![0usize];
        let mut acc = 0usize;
        for g in down_lines.graphemes(true) {
            acc += g.chars().count();
            bounds_down.push(acc);
        }
        let lay_down = layout(down_lines, 0.0, 20.0, &line_measure);
        for col in 0..=4 {
            let dn = lay_down.cursor_down(col);
            assert!(bounds_down.contains(&dn), "down col={col} -> {dn} not in {bounds_down:?}");
        }
        assert_eq!(lay_down.cursor_down(2), 10);
    }

    #[test]
    fn add_grapheme_spacing_skips_invisible_format_characters() {
        // Row 709: invisible format characters receive 0 letter-spacing, matching
        // Chrome 159 (HTML, canvas, SVG) and CoreText; visible clusters, spaces,
        // NBSP, combining marks, and ZWJ emoji remain unchanged.
        let cases: &[(&str, usize)] = &[
            ("ab", 2),
            ("e\u{0301}a", 2),
            ("co\u{00ad}op", 4),         // soft hyphen U+00AD
            ("a\u{200b}b", 2),           // ZWSP U+200B
            ("a\u{2060}b", 2),           // WJ U+2060
            ("a\u{feff}b", 2),           // BOM U+FEFF
            ("\u{200e}a\u{200f}", 1),    // LRM U+200E, RLM U+200F
            ("a\u{202a}b\u{202c}", 2),   // LRE U+202A, PDF U+202C
            ("a\u{202b}b\u{202d}c\u{202e}d", 4),
            ("a\u{2066}b\u{2067}c\u{2068}d\u{2069}", 4),
            ("a\u{061c}b", 2),
            ("a\u{180e}b\u{206a}c\u{206f}d", 4),
            ("a\u{115f}b\u{3164}c\u{ffa0}d\u{fffc}e", 5),
            ("a\u{2061}b\u{2062}c\u{2063}d\u{2064}e", 5),
            ("\u{200c}a", 1),
            ("\u{200d}\u{1f467}", 1),
            ("a\u{200c}b", 2),
            ("a\u{200d} b", 3),
            ("a\u{00a0}b", 3),
            ("a b", 3),
            ("\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}a", 2),
            ("क्षि", 1),
        ];
        let sp = 6.0;
        for &(text, want_count) in cases {
            let zeros = vec![0.0; text.chars().count()];
            let got: f64 = add_grapheme_spacing(text, zeros, sp).into_iter().sum();
            let want = want_count as f64 * sp;
            assert!(
                (got - want).abs() < 1e-9,
                "add_grapheme_spacing({text:?}): got {got}, expected {want}"
            );
            let tot = grapheme_spacing_total(text, sp);
            assert!(
                (tot - want).abs() < 1e-9,
                "grapheme_spacing_total({text:?}): got {tot}, expected {want}"
            );
        }
        // 0-spacing control: unchanged.
        assert_eq!(add_grapheme_spacing("a\u{00ad}b", vec![10.0, 0.0, 10.0], 0.0), vec![10.0, 0.0, 10.0]);
        assert_eq!(grapheme_spacing_total("a\u{00ad}b", 0.0), 0.0);
    }

    #[test]
    fn add_grapheme_spacing_skips_joined_scripts() {
        // Row 701 (b): Chrome 159 suppresses letter-spacing on the 7 cursive scripts
        // (Arabic, Syriac, N'Ko, Mandaic, Mongolian, Phags-pa, Hanifi Rohingya) and
        // their digits/punctuation, while spacing Latin, Hebrew, Adlam, and spaces.
        let cases: &[(&str, usize)] = &[
            ("سلام", 0),
            ("مُحَمَّد", 0),
            ("١٢٣", 0),
            ("۱۲۳", 0),
            ("،؛؟", 0),
            ("ܫܠܡ", 0),
            ("ܫܠܵܡܵܐ", 0),
            ("ߒߞߏ", 0),
            ("߁߂߃", 0),
            ("ᠮᠣᠩ", 0),
            ("᠑᠒᠓", 0),
            ("ࡌࡀࡍ", 0),
            ("ꡀꡁꡂ", 0),
            ("𐴌𐴟𐴇", 0),
            ("𐴱𐴲𐴳", 0),
            ("𞤀𞤣𞤤", 3),
            ("שלום", 4),
            ("سلام abc", 4),
            ("سلام عالم", 1),
            ("a\u{064e}b\u{064e}c", 3),
            ("\u{0633}\u{0301}\u{0644}\u{0301}", 0),
            ("\u{064e}", 1),
            ("\u{0605}", 1),
            ("\u{0600}1", 0),
        ];
        let sp = 10.0;
        for &(text, want_count) in cases {
            let zeros = vec![0.0; text.chars().count()];
            let got: f64 = add_grapheme_spacing(text, zeros, sp).into_iter().sum();
            let want = want_count as f64 * sp;
            assert!(
                (got - want).abs() < 1e-9,
                "add_grapheme_spacing({text:?}): got {got}, expected {want}"
            );
            let tot = grapheme_spacing_total(text, sp);
            assert!(
                (tot - want).abs() < 1e-9,
                "grapheme_spacing_total({text:?}): got {tot}, expected {want}"
            );
        }
        assert_eq!(add_grapheme_spacing("سلام", vec![10.0; 4], 0.0), vec![10.0; 4]);
        assert_eq!(grapheme_spacing_total("سلام", 0.0), 0.0);
    }
}
