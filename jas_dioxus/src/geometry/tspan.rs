//! Per-character-range formatting substructure of Text and TextPath.
//!
//! See `TSPAN.md` at the repository root for the full language-agnostic
//! design. This module covers the Rust side of steps B.3.1 (data model)
//! and B.3.2 (pure-function primitives). Integration with `TextElem` /
//! `TextPathElem` (making `tspans` a field on each) happens in a
//! separate step; this module is standalone so the primitives can be
//! tested against the shared algorithm vectors before that integration.

use crate::geometry::element::{Fill, Stroke, Transform};

/// Three-state per-range fill override on a `Tspan`:
/// - `Option::None` on `Tspan.fill` inherits the enclosing `Text`'s fill.
/// - `Some(TspanFill::None)` suppresses fill (`fill="none"`).
/// - `Some(TspanFill::Paint(f))` overrides with `f`.
///
/// Serializes as `"none"` or as a `Fill` object so clipboard JSON and
/// serde round-trips distinguish all three states from `null` (inherit).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TspanFill {
    None,
    Paint(Fill),
}

impl serde::Serialize for TspanFill {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            TspanFill::None => serializer.serialize_str("none"),
            TspanFill::Paint(f) => f.serialize(serializer),
        }
    }
}

impl<'de> serde::Deserialize<'de> for TspanFill {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let v = serde_json::Value::deserialize(deserializer)?;
        if v.as_str() == Some("none") {
            return Ok(TspanFill::None);
        }
        serde_json::from_value::<Fill>(v)
            .map(TspanFill::Paint)
            .map_err(serde::de::Error::custom)
    }
}

/// Three-state per-range stroke override on a `Tspan` (TSPAN.md):
/// - `Option::None` on `Tspan.stroke` inherits the enclosing `Text`'s stroke.
/// - `Some(TspanStroke::None)` suppresses stroke (`stroke="none"`).
/// - `Some(TspanStroke::Paint(s))` overrides with a whole `Stroke` `s`.
///
/// Serializes as `"none"` or as a `Stroke` object so clipboard JSON and
/// serde round-trips distinguish all three states from `null` (inherit).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TspanStroke {
    None,
    Paint(Stroke),
}

impl serde::Serialize for TspanStroke {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            TspanStroke::None => serializer.serialize_str("none"),
            TspanStroke::Paint(s) => s.serialize(serializer),
        }
    }
}

impl<'de> serde::Deserialize<'de> for TspanStroke {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let v = serde_json::Value::deserialize(deserializer)?;
        if v.as_str() == Some("none") {
            return Ok(TspanStroke::None);
        }
        serde_json::from_value::<Stroke>(v)
            .map(TspanStroke::Paint)
            .map_err(serde::de::Error::custom)
    }
}

/// Stable in-memory tspan identifier.
///
/// Unique within a single `Text` / `TextPath` element. Monotonic `u32`;
/// a fresh id is always strictly greater than every existing id in the
/// element. Not serialized — on SVG load, fresh ids are assigned per
/// tspan starting from 0.
pub type TspanId = u32;

/// A tspan: one contiguous character range inside a `Text` or
/// `TextPath`, carrying per-range attribute overrides.
///
/// All override fields are `None` to mean "inherit the parent
/// element's effective value". See `TSPAN.md` Attribute Inheritance.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Tspan {
    pub id: TspanId,
    pub content: String,
    pub baseline_shift: Option<f64>,
    pub dx: Option<f64>,
    /// Three-state per-range fill override: `None` inherits the enclosing
    /// element's fill, `Some(TspanFill::None)` suppresses it (`fill="none"`),
    /// and `Some(TspanFill::Paint(f))` overrides with `f`.
    pub fill: Option<TspanFill>,
    /// Three-state per-range stroke override: `None` inherits the enclosing
    /// element's stroke, `Some(TspanStroke::None)` suppresses it
    /// (`stroke="none"`), and `Some(TspanStroke::Paint(s))` overrides with `s`.
    pub stroke: Option<TspanStroke>,
    pub font_family: Option<String>,
    pub font_size: Option<f64>,
    pub font_style: Option<String>,
    pub font_variant: Option<String>,
    pub font_weight: Option<String>,
    pub jas_aa_mode: Option<String>,
    pub jas_fractional_widths: Option<bool>,
    pub jas_kerning_mode: Option<String>,
    pub jas_no_break: Option<bool>,
    /// `super`, `sub` or `none`: where the piece stands and at what size, whatever
    /// the text's `baseline_shift` says (TEXT.md).
    pub jas_script: Option<String>,
    /// The piece's own scales in percent, in the place of the text's.
    pub horizontal_scale: Option<f64>,
    pub vertical_scale: Option<f64>,
    /// Marks a tspan as a paragraph wrapper when set to `Some("paragraph")`.
    /// Wrapper tspans implicitly group subsequent content tspans (until
    /// the next wrapper) into one paragraph for the Paragraph panel.
    pub jas_role: Option<String>,
    // ── Paragraph attributes (Phase 3b panel-surface subset) ────
    // Per PARAGRAPH.md §SVG attribute mapping these live on the
    // paragraph wrapper tspan (jas_role == Some("paragraph")). Phase 3b
    // adds the five panel-surface attrs that the Paragraph panel reads
    // when populating its controls; the dialog attrs (justification,
    // hyphenation params) and the remaining panel-surface space-before /
    // space-after / first-line-indent (CSS text-indent) land later.
    /// `jas:left-indent` — pt, unsigned. Effective on paragraph wrapper tspans.
    pub jas_left_indent: Option<f64>,
    /// `jas:right-indent` — pt, unsigned. Effective on paragraph wrapper tspans.
    pub jas_right_indent: Option<f64>,
    /// `jas:hyphenate` — boolean master switch on the paragraph wrapper tspan.
    pub jas_hyphenate: Option<bool>,
    /// `jas:hanging-punctuation` — boolean on the paragraph wrapper tspan.
    pub jas_hanging_punctuation: Option<bool>,
    /// `jas:list-style` — single backing attr for both BULLETS_DROPDOWN
    /// and NUMBERED_LIST_DROPDOWN. Values: bullet-disc, bullet-open-circle,
    /// bullet-square, bullet-open-square, bullet-dash, bullet-check,
    /// num-decimal, num-lower-alpha, num-upper-alpha, num-lower-roman,
    /// num-upper-roman; absent = no marker.
    pub jas_list_style: Option<String>,
    // ── Phase 1b1: remaining panel-surface paragraph attrs ──────
    /// CSS `text-align` on the paragraph wrapper tspan. Values:
    /// `left` / `center` / `right` / `justify`. Combined with
    /// `text_align_last` to drive the 7-button alignment radio group
    /// per PARAGRAPH.md alignment sub-mapping.
    pub text_align: Option<String>,
    /// CSS `text-align-last` on the paragraph wrapper tspan. Values:
    /// `left` / `center` / `right` / `justify`. Only meaningful when
    /// `text_align` is `justify` (otherwise omitted per the spec).
    pub text_align_last: Option<String>,
    /// CSS `text-indent` on the paragraph wrapper tspan — pt, signed.
    /// Negative values produce hanging indents. Backs the
    /// `FIRST_LINE_INDENT_DROPDOWN` panel control.
    pub text_indent: Option<f64>,
    /// `jas:space-before` — pt, unsigned. Vertical space above each
    /// paragraph (omitted before the first paragraph in a text element).
    pub jas_space_before: Option<f64>,
    /// `jas:space-after` — pt, unsigned. Vertical space below each
    /// paragraph.
    pub jas_space_after: Option<f64>,
    // ── Phase 1b2 / 8: Justification-dialog attrs ───────────────
    /// `jas:word-spacing-{min,desired,max}` — percent (0–1000),
    /// soft constraints fed to the every-line composer.
    pub jas_word_spacing_min: Option<f64>,
    pub jas_word_spacing_desired: Option<f64>,
    pub jas_word_spacing_max: Option<f64>,
    /// `jas:letter-spacing-{min,desired,max}` — percent (-100–500),
    /// signed soft constraints for the composer.
    pub jas_letter_spacing_min: Option<f64>,
    pub jas_letter_spacing_desired: Option<f64>,
    pub jas_letter_spacing_max: Option<f64>,
    /// `jas:glyph-scaling-{min,desired,max}` — percent (50–200),
    /// last-resort glyph-width scaling for the composer.
    pub jas_glyph_scaling_min: Option<f64>,
    pub jas_glyph_scaling_desired: Option<f64>,
    pub jas_glyph_scaling_max: Option<f64>,
    /// `jas:auto-leading` — percent of font size used when the
    /// character has Auto leading. Overrides Character's 120% default
    /// for paragraphs in the wrapping element.
    pub jas_auto_leading: Option<f64>,
    /// `jas:single-word-justify` — `justify` / `left` / `center` /
    /// `right`. How a justified line containing only one word is
    /// rendered.
    pub jas_single_word_justify: Option<String>,
    // ── Phase 1b3 / 9: Hyphenation-dialog attrs ────────────────
    /// `jas:hyphenate-min-word` — Words Longer Than N letters
    /// (range 2–25, default 3). Words shorter than this never
    /// hyphenate.
    pub jas_hyphenate_min_word: Option<f64>,
    /// `jas:hyphenate-min-before` — at least N letters appear
    /// before the hyphen (range 1–10, default 1).
    pub jas_hyphenate_min_before: Option<f64>,
    /// `jas:hyphenate-min-after` — at least N letters appear after
    /// the hyphen (range 1–10, default 1).
    pub jas_hyphenate_min_after: Option<f64>,
    /// `jas:hyphenate-limit` — max consecutive hyphen line endings
    /// (range 0–25, 0 = unlimited, default 0).
    pub jas_hyphenate_limit: Option<f64>,
    /// `jas:hyphenate-zone` — pt distance from right margin within
    /// which hyphenation is considered (non-justified paragraphs
    /// only, default 0).
    pub jas_hyphenate_zone: Option<f64>,
    /// `jas:hyphenate-bias` — discrete 7-step (0 = Better Spacing /
    /// cheap hyphens; 6 = Fewer Hyphens / expensive). Wires into
    /// the every-line composer's hyphen penalty.
    pub jas_hyphenate_bias: Option<f64>,
    /// `jas:hyphenate-capitalized` — whether to hyphenate words
    /// starting with a capital letter (default false).
    pub jas_hyphenate_capitalized: Option<bool>,
    pub letter_spacing: Option<f64>,
    pub line_height: Option<f64>,
    pub rotate: Option<f64>,
    pub style_name: Option<String>,
    /// Sorted-set of decoration members (`"underline"`, `"line-through"`).
    /// `None` inherits the parent; `Some([])` is an explicit no-decoration
    /// override; writers sort members alphabetically.
    pub text_decoration: Option<Vec<String>>,
    pub text_rendering: Option<String>,
    pub text_transform: Option<String>,
    pub transform: Option<Transform>,
    pub xml_lang: Option<String>,
}

impl Tspan {
    /// Construct a tspan with empty content, id `0`, and every override
    /// `None`. Mirrors the `tspan_default` algorithm vector.
    pub fn default_tspan() -> Self {
        Self::default()
    }

    /// Resolve this tspan's effective fill against the enclosing element's
    /// fill: inherit when `self.fill` is `None`, suppress on `TspanFill::None`,
    /// or use the tspan's own `Fill`.
    pub fn effective_fill(&self, parent: &Option<Fill>) -> Option<Fill> {
        match self.fill {
            None => *parent,
            Some(TspanFill::None) => None,
            Some(TspanFill::Paint(f)) => Some(f),
        }
    }

    /// Resolve this tspan's effective stroke against the enclosing element's
    /// stroke: inherit when `self.stroke` is `None`, suppress on
    /// `TspanStroke::None`, or use the tspan's own `Stroke`.
    pub fn effective_stroke(&self, parent: &Option<Stroke>) -> Option<Stroke> {
        match self.stroke {
            None => *parent,
            Some(TspanStroke::None) => None,
            Some(TspanStroke::Paint(s)) => Some(s),
        }
    }

    /// Returns `true` if every override field is `None`. A tspan with no
    /// overrides is purely content — it inherits everything from its
    /// parent element.
    pub fn has_no_overrides(&self) -> bool {
        self.baseline_shift.is_none()
            && self.dx.is_none()
            && self.fill.is_none()
            && self.stroke.is_none()
            && self.font_family.is_none()
            && self.font_size.is_none()
            && self.font_style.is_none()
            && self.font_variant.is_none()
            && self.font_weight.is_none()
            && self.jas_aa_mode.is_none()
            && self.jas_fractional_widths.is_none()
            && self.jas_kerning_mode.is_none()
            && self.jas_no_break.is_none()
            && self.jas_script.is_none()
            && self.horizontal_scale.is_none()
            && self.vertical_scale.is_none()
            && self.jas_role.is_none()
            && self.jas_left_indent.is_none()
            && self.jas_right_indent.is_none()
            && self.jas_hyphenate.is_none()
            && self.jas_hanging_punctuation.is_none()
            && self.jas_list_style.is_none()
            && self.text_align.is_none()
            && self.text_align_last.is_none()
            && self.text_indent.is_none()
            && self.jas_space_before.is_none()
            && self.jas_space_after.is_none()
            && self.jas_word_spacing_min.is_none()
            && self.jas_word_spacing_desired.is_none()
            && self.jas_word_spacing_max.is_none()
            && self.jas_letter_spacing_min.is_none()
            && self.jas_letter_spacing_desired.is_none()
            && self.jas_letter_spacing_max.is_none()
            && self.jas_glyph_scaling_min.is_none()
            && self.jas_glyph_scaling_desired.is_none()
            && self.jas_glyph_scaling_max.is_none()
            && self.jas_auto_leading.is_none()
            && self.jas_single_word_justify.is_none()
            && self.jas_hyphenate_min_word.is_none()
            && self.jas_hyphenate_min_before.is_none()
            && self.jas_hyphenate_min_after.is_none()
            && self.jas_hyphenate_limit.is_none()
            && self.jas_hyphenate_zone.is_none()
            && self.jas_hyphenate_bias.is_none()
            && self.jas_hyphenate_capitalized.is_none()
            && self.letter_spacing.is_none()
            && self.line_height.is_none()
            && self.rotate.is_none()
            && self.style_name.is_none()
            && self.text_decoration.is_none()
            && self.text_rendering.is_none()
            && self.text_transform.is_none()
            && self.transform.is_none()
            && self.xml_lang.is_none()
    }
}

/// Returns the concatenation of every tspan's content in reading order.
///
/// This is the derived `Text.content` value; see `TSPAN.md` Primitives.
pub fn concat_content(tspans: &[Tspan]) -> String {
    let total_len: usize = tspans.iter().map(|t| t.content.len()).sum();
    let mut s = String::with_capacity(total_len);
    for t in tspans {
        s.push_str(&t.content);
    }
    s
}

/// Return the current index of the tspan with the given id, or `None` if
/// no such tspan exists (e.g., it was dropped by `merge`).
///
/// O(n) in tspan count. Matches `resolve_id` in `TSPAN.md`.
pub fn resolve_id(tspans: &[Tspan], id: TspanId) -> Option<usize> {
    tspans.iter().position(|t| t.id == id)
}

/// Serialize `tspans` as the rich-clipboard JSON payload described
/// in `TSPAN.md` (Cut/copy section) — a JSON object
/// `{"tspans": [...]}` with each tspan carrying its override fields
/// in snake_case. Ids are stripped (they are per-element internal
/// state); `null` override fields are omitted for compactness.
pub fn tspans_to_json_clipboard(tspans: &[Tspan]) -> String {
    let arr: Vec<serde_json::Value> = tspans.iter().map(|t| {
        let v = serde_json::to_value(t).unwrap();
        if let serde_json::Value::Object(obj) = v {
            let filtered: serde_json::Map<_, _> = obj
                .into_iter()
                .filter(|(k, v)| k != "id" && !v.is_null())
                .collect();
            serde_json::Value::Object(filtered)
        } else {
            v
        }
    }).collect();
    serde_json::to_string(&serde_json::json!({ "tspans": arr })).unwrap()
}

/// Parse a rich-clipboard JSON payload back into a tspan list. Ids
/// are assigned fresh (0, 1, 2, …) — the caller should reassign
/// above the target element's max id when splicing. Returns `None`
/// when the payload shape doesn't match.
pub fn tspans_from_json_clipboard(json_str: &str) -> Option<Vec<Tspan>> {
    let root: serde_json::Value = serde_json::from_str(json_str).ok()?;
    let arr = root.get("tspans")?.as_array()?;
    let mut out = Vec::with_capacity(arr.len());
    for (i, v) in arr.iter().enumerate() {
        let mut obj = v.as_object()?.clone();
        // Drop any accidental id, we always assign fresh.
        obj.remove("id");
        obj.insert("id".into(), serde_json::Value::from(i as u32));
        let tspan: Tspan = serde_json::from_value(serde_json::Value::Object(obj)).ok()?;
        out.push(tspan);
    }
    Some(out)
}

/// Serialize `tspans` as the SVG fragment of the `image/svg+xml` clipboard
/// format: each tspan as the document writes it (TSPAN.md "Cut / copy"). The
/// codec is the document's; see [`crate::geometry::svg::tspans_to_svg_fragment`].
pub fn tspans_to_svg_fragment(tspans: &[Tspan]) -> String {
    crate::geometry::svg::tspans_to_svg_fragment(tspans)
}

/// Parse an `image/svg+xml` clipboard fragment into its flattened tspan list
/// (fresh ids from 0), as the document reader reads a file; `None` when it
/// has no `<text>` with a `<tspan>`. See
/// [`crate::geometry::svg::tspans_from_svg_fragment`].
pub fn tspans_from_svg_fragment(svg_str: &str) -> Option<Vec<Tspan>> {
    crate::geometry::svg::tspans_from_svg_fragment(svg_str)
}

/// Replace soft returns and non-LF line ends (U+000B, U+000C, U+0085, U+2028,
/// U+2029, CRLF, CR) with U+000A so pasted or typed text breaks lines and
/// survives XML 1.0 serialization. Mirrors Python `normalize_text_line_breaks`
/// and Swift `normalizeTextLineBreaks`.
pub fn normalize_text_line_breaks(text: &str) -> std::borrow::Cow<'_, str> {
    let needs = text.chars().any(|c| {
        matches!(c, '\r' | '\u{000B}' | '\u{000C}' | '\u{0085}' | '\u{2028}' | '\u{2029}')
    });
    if !needs {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                out.push('\n');
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
            }
            '\u{000B}' | '\u{000C}' | '\u{0085}' | '\u{2028}' | '\u{2029}' => out.push('\n'),
            _ => out.push(c),
        }
    }
    std::borrow::Cow::Owned(out)
}

/// Normalize line breaks across a pasted tspan list, collapsing CRLF even when
/// `\r` and `\n` sit on adjacent tspans.
pub fn normalize_tspan_line_breaks(mut tspans: Vec<Tspan>) -> Vec<Tspan> {
    let mut prev_ended_cr = false;
    for ts in &mut tspans {
        if ts.content.is_empty() {
            continue;
        }
        let strip_leading_lf = prev_ended_cr && ts.content.starts_with('\n');
        let slice = if strip_leading_lf { &ts.content[1..] } else { &ts.content[..] };
        let ended_cr = slice.ends_with('\r');
        let norm = normalize_text_line_breaks(slice);
        if strip_leading_lf || matches!(norm, std::borrow::Cow::Owned(_)) {
            ts.content = norm.into_owned();
        }
        prev_ended_cr = ended_cr;
    }
    tspans
}

/// Copy every non-`None` override field from `source` into `target`.
/// Does not touch `id` or `content`. Used by the next-typed-character
/// state (the "pending override" template) when applying captured
/// overrides to newly-typed tspans.
pub fn merge_tspan_overrides(target: &mut Tspan, source: &Tspan) {
    macro_rules! copy_if_some {
        ($($f:ident),+) => { $(
            if source.$f.is_some() { target.$f = source.$f.clone(); }
        )+ };
    }
    copy_if_some!(
        baseline_shift, dx, fill, stroke, font_family, font_size, font_style,
        font_variant, font_weight, jas_aa_mode, jas_fractional_widths,
        jas_kerning_mode, jas_no_break, jas_script, horizontal_scale, vertical_scale, jas_role,
        jas_left_indent, jas_right_indent, jas_hyphenate,
        jas_hanging_punctuation, jas_list_style,
        text_align, text_align_last, text_indent,
        jas_space_before, jas_space_after,
        jas_word_spacing_min, jas_word_spacing_desired, jas_word_spacing_max,
        jas_letter_spacing_min, jas_letter_spacing_desired, jas_letter_spacing_max,
        jas_glyph_scaling_min, jas_glyph_scaling_desired, jas_glyph_scaling_max,
        jas_auto_leading, jas_single_word_justify,
        jas_hyphenate_min_word, jas_hyphenate_min_before, jas_hyphenate_min_after,
        jas_hyphenate_limit, jas_hyphenate_zone, jas_hyphenate_bias,
        jas_hyphenate_capitalized,
        letter_spacing, line_height, rotate, style_name, text_decoration,
        text_rendering, text_transform, transform, xml_lang
    );
}

/// Caret side at a tspan boundary. See `TSPAN.md` Text-edit session
/// integration — when a character index lands exactly on the join
/// between two tspans, the affinity decides which side "wins".
///
/// `Left` corresponds to the spec's default: "new text inherits the
/// attributes of the previous character". `Right` is used by callers
/// that explicitly want the caret on the leading edge of the next
/// tspan (e.g. the user just moved the caret rightward across a
/// boundary).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Affinity {
    Left,
    Right,
}

impl Default for Affinity {
    fn default() -> Self {
        Affinity::Left
    }
}

/// Resolve a flat character index to a concrete `(tspan_idx, offset)`
/// position given the tspan list and a caret affinity.
///
/// - Mid-tspan: returns `(i, char_idx - prefix_chars)`.
/// - Boundary between tspan `i` and `i+1`: `Left` returns the end of
///   tspan `i`; `Right` returns the start of tspan `i+1`. The very
///   last boundary (end of the final tspan) always returns the end of
///   that tspan regardless of affinity.
/// - Beyond the last tspan: clamps to the end.
/// - Empty tspan list: returns `(0, 0)`.
pub fn char_to_tspan_pos(
    tspans: &[Tspan],
    char_idx: usize,
    affinity: Affinity,
) -> (usize, usize) {
    if tspans.is_empty() {
        return (0, 0);
    }
    let mut acc = 0usize;
    for (i, t) in tspans.iter().enumerate() {
        let n = t.content.chars().count();
        if char_idx < acc + n {
            return (i, char_idx - acc);
        }
        if char_idx == acc + n {
            if i + 1 == tspans.len() {
                return (i, n);
            }
            return match affinity {
                Affinity::Left => (i, n),
                Affinity::Right => (i + 1, 0),
            };
        }
        acc += n;
    }
    let last = tspans.len() - 1;
    (last, tspans[last].content.chars().count())
}

/// Split the tspan at `tspan_idx` at character `offset`.
///
/// Returns `(new_tspans, left_idx, right_idx)`. `left_idx` and
/// `right_idx` are `None` when the side of the split is out of the list.
///
/// - `offset == 0`: no split; `left_idx = Some(tspan_idx - 1)` or `None`
///   when `tspan_idx == 0`; `right_idx = Some(tspan_idx)`.
/// - `offset == content_len`: no split; `left_idx = Some(tspan_idx)`;
///   `right_idx = Some(tspan_idx + 1)` or `None` at end of list.
/// - Otherwise: the tspan at `tspan_idx` is replaced by two tspans
///   sharing the original's attribute overrides. The left fragment keeps
///   the original's id; the right fragment receives
///   `max(existing ids) + 1` (a fresh id). Left/right indices are
///   `tspan_idx` and `tspan_idx + 1`.
///
/// Panics if `tspan_idx >= tspans.len()` or `offset > content_len`.
pub fn split(
    tspans: &[Tspan],
    tspan_idx: usize,
    offset: usize,
) -> (Vec<Tspan>, Option<usize>, Option<usize>) {
    assert!(
        tspan_idx < tspans.len(),
        "split: tspan_idx {} out of range ({} tspans)",
        tspan_idx,
        tspans.len()
    );
    let t = &tspans[tspan_idx];
    let content_len_chars = t.content.chars().count();
    assert!(
        offset <= content_len_chars,
        "split: offset {} exceeds tspan content length {}",
        offset,
        content_len_chars
    );

    if offset == 0 {
        let left = if tspan_idx > 0 { Some(tspan_idx - 1) } else { None };
        return (tspans.to_vec(), left, Some(tspan_idx));
    }
    if offset == content_len_chars {
        let right = if tspan_idx + 1 < tspans.len() {
            Some(tspan_idx + 1)
        } else {
            None
        };
        return (tspans.to_vec(), Some(tspan_idx), right);
    }

    let max_id = tspans.iter().map(|t| t.id).max().unwrap_or(0);
    let right_id = max_id + 1;

    let byte_offset: usize = t.content.chars().take(offset).map(|c| c.len_utf8()).sum();
    let mut left = t.clone();
    left.content = t.content[..byte_offset].to_string();
    let mut right = t.clone();
    right.content = t.content[byte_offset..].to_string();
    right.id = right_id;

    let mut result = Vec::with_capacity(tspans.len() + 1);
    result.extend_from_slice(&tspans[..tspan_idx]);
    result.push(left);
    result.push(right);
    result.extend_from_slice(&tspans[tspan_idx + 1..]);
    (result, Some(tspan_idx), Some(tspan_idx + 1))
}

/// Split tspans so that the character range `[char_start, char_end)` of
/// the concatenated content is covered exactly by a contiguous run of
/// tspans. Returns `(new_tspans, first_idx, last_idx)` with the
/// first/last indices inclusive, both `None` when the range is empty.
///
/// Panics if `char_start > char_end` or `char_end` exceeds the total
/// content length.
pub fn split_range(
    tspans: &[Tspan],
    char_start: usize,
    char_end: usize,
) -> (Vec<Tspan>, Option<usize>, Option<usize>) {
    assert!(
        char_start <= char_end,
        "split_range: char_start {} > char_end {}",
        char_start,
        char_end
    );
    let total: usize = tspans.iter().map(|t| t.content.chars().count()).sum();
    assert!(
        char_end <= total,
        "split_range: char_end {} exceeds content length {}",
        char_end,
        total
    );

    if char_start == char_end {
        return (tspans.to_vec(), None, None);
    }

    let mut next_id: TspanId = tspans
        .iter()
        .map(|t| t.id)
        .max()
        .map(|m| m + 1)
        .unwrap_or(0);
    let mut result: Vec<Tspan> = Vec::with_capacity(tspans.len() + 2);
    let mut first_idx: Option<usize> = None;
    let mut last_idx: Option<usize> = None;
    let mut cursor = 0usize;

    for t in tspans {
        let len = t.content.chars().count();
        let tspan_start = cursor;
        let tspan_end = cursor + len;
        let overlap_start = char_start.max(tspan_start);
        let overlap_end = char_end.min(tspan_end);

        if overlap_start >= overlap_end {
            result.push(t.clone());
        } else {
            let local_start = overlap_start - tspan_start;
            let local_end = overlap_end - tspan_start;
            let byte_start: usize = t
                .content
                .chars()
                .take(local_start)
                .map(|c| c.len_utf8())
                .sum();
            let byte_end: usize = t
                .content
                .chars()
                .take(local_end)
                .map(|c| c.len_utf8())
                .sum();

            if local_start > 0 {
                let mut prefix = t.clone();
                prefix.content = t.content[..byte_start].to_string();
                // prefix keeps the original id
                result.push(prefix);
            }

            let mut middle = t.clone();
            middle.content = t.content[byte_start..byte_end].to_string();
            if local_start > 0 {
                // middle is the right side of the char_start split → fresh id
                middle.id = next_id;
                next_id += 1;
            }
            let middle_idx = result.len();
            if first_idx.is_none() {
                first_idx = Some(middle_idx);
            }
            last_idx = Some(middle_idx);
            result.push(middle);

            if local_end < len {
                let mut suffix = t.clone();
                suffix.content = t.content[byte_end..].to_string();
                // suffix is the right side of the char_end split → fresh id
                suffix.id = next_id;
                next_id += 1;
                result.push(suffix);
            }
        }

        cursor = tspan_end;
    }

    (result, first_idx, last_idx)
}

/// Whether `t` marks where a paragraph starts and carries the paragraph's
/// attributes. It is empty, except in files that write the paragraph's letters
/// into it.
pub fn is_paragraph_marker(t: &Tspan) -> bool {
    t.jas_role.as_deref() == Some("paragraph")
}

/// Merge adjacent tspans with identical resolved override sets, and drop the
/// empty ones, but for the marker of a paragraph that has letters: it carries
/// the paragraph's attributes, and nothing is merged across it.
///
/// A text with no letters keeps its first marker, if it has one, and one empty
/// tspan (the "at least one tspan" invariant).
///
/// The surviving (left) tspan keeps its id; the right tspan's id is
/// dropped.
pub fn merge(tspans: &[Tspan]) -> Vec<Tspan> {
    if tspans.iter().all(|t| t.content.is_empty()) {
        let Some(marker) = tspans.iter().find(|t| is_paragraph_marker(t)) else {
            return vec![Tspan::default_tspan()];
        };
        let body = Tspan { id: marker.id + 1, ..Tspan::default_tspan() };
        return vec![marker.clone(), body];
    }

    // Only a marker is ever empty in the result.
    fn drop_bare_marker(result: &mut Vec<Tspan>) {
        if result.last().is_some_and(|t| t.content.is_empty()) {
            result.pop();
        }
    }
    let mut result: Vec<Tspan> = Vec::with_capacity(tspans.len());
    for t in tspans {
        let marker = is_paragraph_marker(t);
        if t.content.is_empty() && !marker {
            continue;
        }
        if marker {
            drop_bare_marker(&mut result);
        }
        match result.last_mut() {
            Some(prev) if !marker && !is_paragraph_marker(prev) && attrs_equal(prev, t) => {
                prev.content.push_str(&t.content);
            }
            _ => {
                result.push(t.clone());
            }
        }
    }
    drop_bare_marker(&mut result);
    result
}

/// Returns `true` when the two tspans share identical override sets
/// (every optional field equal). Content and id are ignored.
fn attrs_equal(a: &Tspan, b: &Tspan) -> bool {
    a.baseline_shift == b.baseline_shift
        && a.dx == b.dx
        && a.fill == b.fill
        && a.stroke == b.stroke
        && a.font_family == b.font_family
        && a.font_size == b.font_size
        && a.font_style == b.font_style
        && a.font_variant == b.font_variant
        && a.font_weight == b.font_weight
        && a.jas_aa_mode == b.jas_aa_mode
        && a.jas_fractional_widths == b.jas_fractional_widths
        && a.jas_kerning_mode == b.jas_kerning_mode
        && a.jas_no_break == b.jas_no_break
        && a.jas_script == b.jas_script
        && a.horizontal_scale == b.horizontal_scale
        && a.vertical_scale == b.vertical_scale
        && a.letter_spacing == b.letter_spacing
        && a.line_height == b.line_height
        && a.rotate == b.rotate
        && a.style_name == b.style_name
        && a.text_decoration == b.text_decoration
        && a.text_rendering == b.text_rendering
        && a.text_transform == b.text_transform
        && a.transform == b.transform
        && a.xml_lang == b.xml_lang
}

/// Extract the covered slice `[char_start, char_end)` of the input
/// as a fresh tspan list. Each returned tspan carries its source
/// tspan's overrides and id, with `content` truncated to the
/// overlap. Empty range → empty Vec. Out-of-range bounds saturate.
///
/// Building block for tspan-aware clipboard: `copy_range` produces
/// the tspan payload to stash, and `insert_tspans_at` consumes it
/// at paste time.
pub fn copy_range(original: &[Tspan], char_start: usize, char_end: usize) -> Vec<Tspan> {
    if char_start >= char_end {
        return Vec::new();
    }
    let total: usize = original.iter().map(|t| t.content.chars().count()).sum();
    let start = char_start.min(total);
    let end = char_end.min(total);
    if start >= end {
        return Vec::new();
    }

    let mut result = Vec::new();
    let mut cursor = 0usize;
    for t in original {
        let t_len = t.content.chars().count();
        let t_start = cursor;
        let t_end = cursor + t_len;
        let overlap_start = start.max(t_start);
        let overlap_end = end.min(t_end);
        if overlap_start < overlap_end {
            let local_start = overlap_start - t_start;
            let local_end = overlap_end - t_start;
            let byte_start: usize = t.content.chars().take(local_start).map(|c| c.len_utf8()).sum();
            let byte_end: usize = t.content.chars().take(local_end).map(|c| c.len_utf8()).sum();
            let mut cloned = t.clone();
            cloned.content = t.content[byte_start..byte_end].to_string();
            result.push(cloned);
        }
        cursor = t_end;
    }
    result
}

/// Splice `to_insert` into `original` at character position
/// `char_pos`. When `char_pos` lands inside a tspan, that tspan
/// splits around the insertion; when at a boundary, the new tspans
/// slot between neighbours cleanly; at a paragraph's end they go
/// before the next paragraph's marker. Ids on `to_insert` are
/// reassigned to avoid collision with `original`'s ids, so the
/// caller can reuse tspans copied from the same or a different
/// element without worrying about id clashes.
///
/// Runs the final `merge` pass so adjacent tspans whose overrides
/// match collapse automatically.
pub fn insert_tspans_at(
    original: &[Tspan],
    char_pos: usize,
    to_insert: &[Tspan],
) -> Vec<Tspan> {
    // Empty insertion: no-op. Empty-content-only tspans drop out
    // via merge, so treat them as empty too.
    let nonempty = to_insert.iter().any(|t| !t.content.is_empty());
    if !nonempty {
        return original.to_vec();
    }

    // Re-id to_insert to sit above original's max id.
    let base_max = original.iter().map(|t| t.id).max().unwrap_or(0);
    let mut next_id = base_max + 1;
    let reindexed: Vec<Tspan> = to_insert.iter().map(|t| {
        let mut cloned = t.clone();
        cloned.id = next_id;
        next_id += 1;
        cloned
    }).collect();

    // Split original at char_pos into left / right halves.
    let total: usize = original.iter().map(|t| t.content.chars().count()).sum();
    let pos = char_pos.min(total);
    let mut before: Vec<Tspan> = Vec::new();
    let mut after: Vec<Tspan> = Vec::new();
    let mut cursor = 0usize;
    for t in original {
        let t_len = t.content.chars().count();
        let t_end = cursor + t_len;
        let next_paragraph = t_len == 0 && pos > 0 && cursor == pos;
        if t_end <= pos && !next_paragraph {
            before.push(t.clone());
        } else if cursor >= pos {
            after.push(t.clone());
        } else {
            let local = pos - cursor;
            let byte: usize = t.content.chars().take(local).map(|c| c.len_utf8()).sum();
            let mut left = t.clone();
            left.content = t.content[..byte].to_string();
            before.push(left);
            // Right half gets a fresh id (max + inserted + 1) to
            // avoid colliding with the left half that keeps the
            // original id.
            let mut right = t.clone();
            right.id = next_id;
            next_id += 1;
            right.content = t.content[byte..].to_string();
            after.push(right);
        }
        cursor = t_end;
    }

    let mut result: Vec<Tspan> =
        Vec::with_capacity(before.len() + reindexed.len() + after.len());
    result.extend(before);
    result.extend(reindexed);
    result.extend(after);
    merge(&result)
}

/// Reconcile a new flat content string back onto the original tspan
/// structure, preserving per-range attribute overrides where possible.
///
/// The unchanged common prefix and suffix (measured in bytes, snapped
/// to UTF-8 char boundaries) keep their original tspan assignments.
/// The changed middle region is absorbed into the first tspan that
/// overlaps it — extending that tspan's content — with subsequent
/// overlapping tspans truncated to their post-middle suffix. The
/// result is passed through `merge` to drop empty tspans and combine
/// adjacent ones whose override sets now match.
///
/// Used by the text-edit session commit path: if the user's edits
/// didn't touch a stretch of text that lived in a bold tspan, that
/// tspan's bold override survives. Any edit that fully replaces a
/// tspan's content collapses its overrides into the neighbour that
/// absorbed the change.
pub fn reconcile_content(original: &[Tspan], new_content: &str) -> Vec<Tspan> {
    let old_content = concat_content(original);
    if old_content == new_content {
        return original.to_vec();
    }
    if original.is_empty() {
        let mut t = Tspan::default_tspan();
        t.content = new_content.to_string();
        return vec![t];
    }

    let old_bytes = old_content.as_bytes();
    let new_bytes = new_content.as_bytes();

    // Longest common prefix (byte-level), snapped to a UTF-8 boundary.
    let max_prefix = old_bytes.len().min(new_bytes.len());
    let mut prefix_len = 0;
    while prefix_len < max_prefix && old_bytes[prefix_len] == new_bytes[prefix_len] {
        prefix_len += 1;
    }
    while prefix_len > 0 && !old_content.is_char_boundary(prefix_len) {
        prefix_len -= 1;
    }

    // Longest common suffix, bounded so it doesn't overlap the prefix.
    let max_suffix = (old_bytes.len() - prefix_len).min(new_bytes.len() - prefix_len);
    let mut suffix_len = 0;
    while suffix_len < max_suffix
        && old_bytes[old_bytes.len() - 1 - suffix_len]
            == new_bytes[new_bytes.len() - 1 - suffix_len]
    {
        suffix_len += 1;
    }
    while suffix_len > 0
        && !old_content.is_char_boundary(old_bytes.len() - suffix_len)
    {
        suffix_len -= 1;
    }

    // Changed region in bytes: old[prefix..old_len-suffix), new[prefix..new_len-suffix).
    let old_mid_start = prefix_len;
    let old_mid_end = old_bytes.len() - suffix_len;
    let new_middle = &new_content[prefix_len..new_bytes.len() - suffix_len];

    // Pure insertion at a boundary (old middle is empty): find the
    // tspan containing old_mid_start and splice new_middle into its
    // content. Keeps all override assignments intact.
    if old_mid_start == old_mid_end {
        let mut result = original.to_vec();
        let mut pos = old_mid_start;
        let mut absorbed = false;
        for tspan in result.iter_mut() {
            let t_len = tspan.content.len();
            if t_len == 0 && is_paragraph_marker(tspan) {
                continue;
            }
            if pos <= t_len {
                let mut s = String::with_capacity(t_len + new_middle.len());
                s.push_str(&tspan.content[..pos]);
                s.push_str(new_middle);
                s.push_str(&tspan.content[pos..]);
                tspan.content = s;
                absorbed = true;
                break;
            }
            pos -= t_len;
        }
        if !absorbed {
            // A paragraph's marker and nothing else.
            let id = result.iter().map(|t| t.id).max().map_or(0, |m| m + 1);
            result.push(Tspan { id, content: new_middle.to_string(), ..Tspan::default_tspan() });
        }
        return merge(&result);
    }

    // Replacement (including pure deletion): walk tspans and absorb
    // new_middle into the first tspan that overlaps the changed
    // region. Tspans fully before / after pass through; a tspan
    // fully inside the middle ends up with empty content and is
    // dropped by the subsequent merge pass.
    let mut result: Vec<Tspan> = Vec::with_capacity(original.len() + 1);
    let mut cursor_bytes = 0usize;
    let mut middle_consumed = false;

    for tspan in original {
        let t_start = cursor_bytes;
        let t_end = cursor_bytes + tspan.content.len();

        if t_end <= old_mid_start {
            result.push(tspan.clone());
        } else if t_start >= old_mid_end {
            result.push(tspan.clone());
        } else {
            let before_len = old_mid_start.saturating_sub(t_start);
            let after_off_in_tspan = if t_end > old_mid_end {
                old_mid_end - t_start
            } else {
                tspan.content.len()
            };
            let before = &tspan.content[..before_len];
            let after = if t_end > old_mid_end {
                &tspan.content[after_off_in_tspan..]
            } else {
                ""
            };

            let mut new_tspan_content =
                String::with_capacity(before.len() + after.len() + new_middle.len());
            new_tspan_content.push_str(before);
            if !middle_consumed {
                new_tspan_content.push_str(new_middle);
                middle_consumed = true;
            }
            new_tspan_content.push_str(after);

            if !new_tspan_content.is_empty() {
                let mut new_tspan = tspan.clone();
                new_tspan.content = new_tspan_content;
                result.push(new_tspan);
            }
        }
        cursor_bytes = t_end;
    }

    if result.is_empty() {
        result.push(Tspan::default_tspan());
    }

    merge(&result)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Absolute path to the shared test-fixture root.
    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../test_fixtures");

    fn load(path: &str) -> serde_json::Value {
        let full = format!("{}/{}", FIXTURES, path);
        let raw = std::fs::read_to_string(&full)
            .unwrap_or_else(|e| panic!("read {}: {}", full, e));
        serde_json::from_str(&raw).unwrap_or_else(|e| panic!("parse {}: {}", full, e))
    }

    fn parse_tspans(v: &serde_json::Value) -> Vec<Tspan> {
        serde_json::from_value(v.clone()).expect("parse tspan list")
    }

    fn opt_usize(v: &serde_json::Value) -> Option<usize> {
        v.as_u64().map(|n| n as usize)
    }

    // ── default_tspan ───────────────────────────────────────────────

    #[test]
    fn default_tspan_returns_empty_with_id_zero() {
        let file = load("algorithms/tspan_default.json");
        let vectors = file["vectors"].as_array().unwrap();
        for v in vectors {
            let expected: Tspan = serde_json::from_value(v["expected"].clone()).unwrap();
            let got = Tspan::default_tspan();
            assert_eq!(got, expected, "vector {}", v["name"]);
            assert_eq!(got.id, 0);
            assert!(got.content.is_empty());
            assert!(got.has_no_overrides());
        }
    }

    // ── concat_content ──────────────────────────────────────────────

    #[test]
    fn concat_content_matches_fixtures() {
        let file = load("algorithms/tspan_concat_content.json");
        let vectors = file["vectors"].as_array().unwrap();
        for v in vectors {
            let tspans = parse_tspans(&v["tspans"]);
            let expected = v["expected"].as_str().unwrap();
            assert_eq!(concat_content(&tspans), expected, "vector {}", v["name"]);
        }
    }

    // ── split ───────────────────────────────────────────────────────

    #[test]
    fn split_matches_fixtures() {
        let file = load("algorithms/tspan_split.json");
        let vectors = file["vectors"].as_array().unwrap();
        for v in vectors {
            let input = &v["input"];
            let tspans = parse_tspans(&input["tspans"]);
            let idx = input["tspan_idx"].as_u64().unwrap() as usize;
            let offset = input["offset"].as_u64().unwrap() as usize;

            let (got, got_left, got_right) = split(&tspans, idx, offset);

            let expected = &v["expected"];
            let expected_tspans = parse_tspans(&expected["tspans"]);
            let expected_left = opt_usize(&expected["left_idx"]);
            let expected_right = opt_usize(&expected["right_idx"]);

            assert_eq!(got, expected_tspans, "vector {} tspans", v["name"]);
            assert_eq!(got_left, expected_left, "vector {} left_idx", v["name"]);
            assert_eq!(got_right, expected_right, "vector {} right_idx", v["name"]);
        }
    }

    // ── split_range ─────────────────────────────────────────────────

    #[test]
    fn split_range_matches_fixtures() {
        let file = load("algorithms/tspan_split_range.json");
        let vectors = file["vectors"].as_array().unwrap();
        for v in vectors {
            let input = &v["input"];
            let tspans = parse_tspans(&input["tspans"]);
            let start = input["char_start"].as_u64().unwrap() as usize;
            let end = input["char_end"].as_u64().unwrap() as usize;

            let (got, got_first, got_last) = split_range(&tspans, start, end);

            let expected = &v["expected"];
            let expected_tspans = parse_tspans(&expected["tspans"]);
            let expected_first = opt_usize(&expected["first_idx"]);
            let expected_last = opt_usize(&expected["last_idx"]);

            assert_eq!(got, expected_tspans, "vector {} tspans", v["name"]);
            assert_eq!(got_first, expected_first, "vector {} first_idx", v["name"]);
            assert_eq!(got_last, expected_last, "vector {} last_idx", v["name"]);
        }
    }

    // ── merge ───────────────────────────────────────────────────────

    #[test]
    fn merge_matches_fixtures() {
        let file = load("algorithms/tspan_merge.json");
        let vectors = file["vectors"].as_array().unwrap();
        for v in vectors {
            let input_tspans = parse_tspans(&v["input"]["tspans"]);
            let expected_tspans = parse_tspans(&v["expected"]["tspans"]);
            let got = merge(&input_tspans);
            assert_eq!(got, expected_tspans, "vector {}", v["name"]);
        }
    }

    #[test]
    fn reconcile_matches_fixtures() {
        for v in load("algorithms/tspan_reconcile.json")["vectors"].as_array().unwrap() {
            let got = reconcile_content(&parse_tspans(&v["input"]["tspans"]), v["input"]["content"].as_str().unwrap());
            assert_eq!(got, parse_tspans(&v["expected"]["tspans"]), "vector {}", v["name"]);
        }
    }

    #[test]
    fn insert_matches_fixtures() {
        for v in load("algorithms/tspan_insert.json")["vectors"].as_array().unwrap() {
            let input = &v["input"];
            let at = input["at"].as_u64().unwrap() as usize;
            let got = insert_tspans_at(&parse_tspans(&input["tspans"]), at, &parse_tspans(&input["insert"]));
            assert_eq!(got, parse_tspans(&v["expected"]["tspans"]), "vector {}", v["name"]);
        }
    }

    // ── resolve_id ──────────────────────────────────────────────────

    #[test]
    fn resolve_id_matches_fixtures() {
        let file = load("algorithms/tspan_resolve_id.json");
        let vectors = file["vectors"].as_array().unwrap();
        for v in vectors {
            let input = &v["input"];
            let tspans = parse_tspans(&input["tspans"]);
            let id = input["id"].as_u64().unwrap() as TspanId;

            let got = resolve_id(&tspans, id);
            let expected = opt_usize(&v["expected"]);

            assert_eq!(got, expected, "vector {}", v["name"]);
        }
    }

    // ── Hand-written sanity tests that don't depend on fixtures ─────

    #[test]
    fn split_preserves_attribute_overrides_on_both_sides() {
        let original = Tspan {
            id: 0,
            content: "Hello".to_string(),
            font_weight: Some("bold".to_string()),
            ..Tspan::default_tspan()
        };
        let (got, _left, _right) = split(&[original.clone()], 0, 2);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].font_weight.as_deref(), Some("bold"));
        assert_eq!(got[1].font_weight.as_deref(), Some("bold"));
        assert_eq!(got[0].content, "He");
        assert_eq!(got[1].content, "llo");
        assert_eq!(got[0].id, 0);
        assert_eq!(got[1].id, 1);
    }

    #[test]
    fn merge_preserves_attribute_overrides() {
        let a = Tspan {
            id: 0,
            content: "A".to_string(),
            font_weight: Some("bold".to_string()),
            ..Tspan::default_tspan()
        };
        let b = Tspan {
            id: 1,
            content: "B".to_string(),
            font_weight: Some("bold".to_string()),
            ..Tspan::default_tspan()
        };
        let got = merge(&[a, b]);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].content, "AB");
        assert_eq!(got[0].font_weight.as_deref(), Some("bold"));
        assert_eq!(got[0].id, 0);
    }

    #[test]
    fn merge_does_not_combine_different_overrides() {
        let a = Tspan {
            id: 0,
            content: "A".to_string(),
            font_weight: Some("bold".to_string()),
            ..Tspan::default_tspan()
        };
        let b = Tspan {
            id: 1,
            content: "B".to_string(),
            font_weight: Some("normal".to_string()),
            ..Tspan::default_tspan()
        };
        let got = merge(&[a, b]);
        assert_eq!(got.len(), 2);
    }

    #[test]
    fn resolve_id_after_merge_loses_right_id() {
        let a = Tspan {
            id: 0,
            content: "A".to_string(),
            ..Tspan::default_tspan()
        };
        let b = Tspan {
            id: 3,
            content: "B".to_string(),
            ..Tspan::default_tspan()
        };
        let merged = merge(&[a, b]);
        assert_eq!(resolve_id(&merged, 0), Some(0));
        assert_eq!(resolve_id(&merged, 3), None);
    }

    // ── reconcile_content ──────────────────────────────────────

    fn bold(s: &str) -> Tspan {
        Tspan {
            content: s.to_string(),
            font_weight: Some("bold".into()),
            ..Tspan::default_tspan()
        }
    }
    fn plain(s: &str) -> Tspan {
        Tspan { content: s.to_string(), ..Tspan::default_tspan() }
    }

    #[test]
    fn reconcile_identity_passes_through() {
        let tspans = vec![plain("Hello "), bold("world")];
        let r = reconcile_content(&tspans, "Hello world");
        assert_eq!(r, tspans);
    }

    #[test]
    fn reconcile_append_extends_last_tspan() {
        // "Hello world" → "Hello world!": '!' is pure suffix append.
        // The trailing bold "world" absorbs the new '!'.
        let tspans = vec![plain("Hello "), bold("world")];
        let r = reconcile_content(&tspans, "Hello world!");
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].content, "Hello ");
        assert_eq!(r[1].content, "world!");
        assert_eq!(r[1].font_weight.as_deref(), Some("bold"));
    }

    #[test]
    fn reconcile_prepend_extends_first_tspan() {
        let tspans = vec![plain("Hello "), bold("world")];
        let r = reconcile_content(&tspans, "Say Hello world");
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].content, "Say Hello ");
        assert_eq!(r[1].content, "world");
        assert_eq!(r[1].font_weight.as_deref(), Some("bold"));
    }

    #[test]
    fn reconcile_edit_inside_a_tspan_preserves_neighbours() {
        // "Hello world" → "Hellooo world": insert "oo" inside the
        // plain tspan. Bold "world" preserved untouched.
        let tspans = vec![plain("Hello "), bold("world")];
        let r = reconcile_content(&tspans, "Hellooo world");
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].content, "Hellooo ");
        assert!(r[0].font_weight.is_none());
        assert_eq!(r[1].content, "world");
        assert_eq!(r[1].font_weight.as_deref(), Some("bold"));
    }

    #[test]
    fn reconcile_delete_inside_a_tspan() {
        // "Hello world" → "Helo world": drop one 'l' from the plain tspan.
        let tspans = vec![plain("Hello "), bold("world")];
        let r = reconcile_content(&tspans, "Helo world");
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].content, "Helo ");
        assert_eq!(r[1].content, "world");
        assert_eq!(r[1].font_weight.as_deref(), Some("bold"));
    }

    #[test]
    fn reconcile_change_absorbs_into_first_overlapping_tspan() {
        // "Hello world" → "HelloXXworld": the middle " " vanishes,
        // "XX" inserted, touching both tspans. First overlapping
        // (plain "Hello ") absorbs the change.
        let tspans = vec![plain("Hello "), bold("world")];
        let r = reconcile_content(&tspans, "HelloXXworld");
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].content, "HelloXX");
        assert!(r[0].font_weight.is_none());
        assert_eq!(r[1].content, "world");
        assert_eq!(r[1].font_weight.as_deref(), Some("bold"));
    }

    #[test]
    fn reconcile_delete_all_yields_single_default_tspan() {
        let tspans = vec![plain("Hello "), bold("world")];
        let r = reconcile_content(&tspans, "");
        assert_eq!(r.len(), 1);
        assert!(r[0].content.is_empty());
        assert!(r[0].has_no_overrides());
    }

    #[test]
    fn reconcile_full_replacement_collapses_to_single_tspan() {
        // Every char changes → no common prefix / suffix. Middle is
        // the whole new content, absorbed into the first tspan.
        let tspans = vec![plain("abc"), bold("def")];
        let r = reconcile_content(&tspans, "xyz");
        // After merge: one tspan with "xyz" (plus plain's override set).
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].content, "xyz");
    }

    #[test]
    fn reconcile_preserves_utf8_boundaries() {
        // Multibyte chars on each side of the edit: the back-off
        // logic must not split a codepoint.
        let tspans = vec![plain("café "), bold("naïve")];
        let r = reconcile_content(&tspans, "café plus naïve");
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].content, "café plus ");
        assert_eq!(r[1].content, "naïve");
        assert_eq!(r[1].font_weight.as_deref(), Some("bold"));
    }

    #[test]
    fn reconcile_runs_merge_cleanup() {
        // After editing, adjacent tspans with matching overrides
        // collapse via the merge primitive.
        let tspans = vec![plain("a"), plain("b"), bold("C")];
        // Remove the 'C' → merge should collapse "a"+"b" into one tspan.
        let r = reconcile_content(&tspans, "ab");
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].content, "ab");
    }

    // ── copy_range ──────────────────────────────────────────────

    #[test]
    fn copy_range_empty_returns_empty() {
        let tspans = vec![plain("hello")];
        assert!(copy_range(&tspans, 2, 2).is_empty());
        assert!(copy_range(&tspans, 3, 1).is_empty());
    }

    #[test]
    fn copy_range_inside_single_tspan_preserves_overrides() {
        let tspans = vec![bold("bold text")];
        let r = copy_range(&tspans, 5, 9);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].content, "text");
        assert_eq!(r[0].font_weight.as_deref(), Some("bold"));
    }

    #[test]
    fn copy_range_across_boundary_returns_both_partial_tspans() {
        // "foo" + bold "bar": copy chars 1..5 → "oo" + "ba"
        let tspans = vec![plain("foo"), bold("bar")];
        let r = copy_range(&tspans, 1, 5);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].content, "oo");
        assert!(r[0].font_weight.is_none());
        assert_eq!(r[1].content, "ba");
        assert_eq!(r[1].font_weight.as_deref(), Some("bold"));
    }

    #[test]
    fn copy_range_end_saturates_to_total() {
        let tspans = vec![plain("hi")];
        let r = copy_range(&tspans, 0, 999);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].content, "hi");
    }

    // ── insert_tspans_at ────────────────────────────────────────

    #[test]
    fn insert_tspans_at_boundary_between_tspans() {
        // "foo" + bold "bar"; insert bold "X" at char_pos=3 (boundary).
        let base = vec![plain("foo"), bold("bar")];
        let ins = vec![bold("X")];
        let r = insert_tspans_at(&base, 3, &ins);
        // Expect: foo | bold X | bold bar → merge collapses boldX+boldbar
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].content, "foo");
        assert_eq!(r[1].content, "Xbar");
        assert_eq!(r[1].font_weight.as_deref(), Some("bold"));
    }

    #[test]
    fn insert_tspans_at_inside_a_tspan_splits() {
        // Plain "hello"; insert bold "X" at char_pos=2.
        let base = vec![plain("hello")];
        let ins = vec![bold("X")];
        let r = insert_tspans_at(&base, 2, &ins);
        // Expect: plain "he" | bold "X" | plain "llo"
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].content, "he");
        assert!(r[0].font_weight.is_none());
        assert_eq!(r[1].content, "X");
        assert_eq!(r[1].font_weight.as_deref(), Some("bold"));
        assert_eq!(r[2].content, "llo");
        assert!(r[2].font_weight.is_none());
    }

    #[test]
    fn insert_tspans_at_prepend_at_position_zero() {
        let base = vec![plain("hello")];
        let ins = vec![bold("Say ")];
        let r = insert_tspans_at(&base, 0, &ins);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].content, "Say ");
        assert_eq!(r[0].font_weight.as_deref(), Some("bold"));
        assert_eq!(r[1].content, "hello");
    }

    #[test]
    fn insert_tspans_at_append_at_end() {
        let base = vec![plain("hello")];
        let ins = vec![bold("!")];
        let r = insert_tspans_at(&base, 5, &ins);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].content, "hello");
        assert_eq!(r[1].content, "!");
        assert_eq!(r[1].font_weight.as_deref(), Some("bold"));
    }

    #[test]
    fn insert_tspans_at_reassigns_ids() {
        let base = vec![Tspan { id: 0, content: "abc".into(), ..Tspan::default_tspan() }];
        let ins = vec![
            Tspan { id: 0, content: "X".into(), font_weight: Some("bold".into()),
                    ..Tspan::default_tspan() },
        ];
        let r = insert_tspans_at(&base, 1, &ins);
        // All ids must be distinct.
        let mut ids: Vec<u32> = r.iter().map(|t| t.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), r.len());
    }

    #[test]
    fn insert_empty_is_noop() {
        let base = vec![plain("hello")];
        assert_eq!(insert_tspans_at(&base, 2, &[]), base);
        assert_eq!(insert_tspans_at(&base, 2, &[plain("")]), base);
    }

    #[test]
    fn copy_then_insert_roundtrip_preserves_overrides() {
        // "foo" + bold "bar": copy "bar", paste at 0 → bold "bar" + "foo" + bold "bar"
        let base = vec![plain("foo"), bold("bar")];
        let clipboard = copy_range(&base, 3, 6);
        let r = insert_tspans_at(&base, 0, &clipboard);
        assert_eq!(concat_content(&r), "barfoobar");
        // Original bold "bar" preserved; new prefix "bar" also bold via clipboard.
        assert!(r.iter().any(|t| t.content.contains("bar") && t.font_weight.as_deref() == Some("bold")));
    }

    // ── rich clipboard: JSON + SVG formats ─────────────────────────

    #[test]
    fn json_clipboard_roundtrip_preserves_content_and_overrides() {
        let src = vec![
            plain("foo"),
            bold("bar"),
        ];
        let json = tspans_to_json_clipboard(&src);
        let back = tspans_from_json_clipboard(&json).expect("parse");
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].content, "foo");
        assert!(back[0].font_weight.is_none());
        assert_eq!(back[1].content, "bar");
        assert_eq!(back[1].font_weight.as_deref(), Some("bold"));
    }

    /// A range's scale (the tspan's `transform`) is in the clipboard
    /// payload, in the shape Swift's reader takes: `"transform":{"a":…}`.
    #[test]
    fn json_clipboard_carries_a_ranges_scale() {
        let t = Tspan { content: "x".into(),
                        transform: Some(crate::geometry::element::Transform { a: 1.5, b: 0.0, c: 0.0, d: 0.8, e: 0.0, f: 0.0 }),
                        ..Tspan::default_tspan() };
        let json = tspans_to_json_clipboard(&[t.clone()]);
        assert!(json.contains(r#""transform":{"a":1.5,"b":0.0,"c":0.0,"d":0.8,"e":0.0,"f":0.0}"#), "{json}");
        assert_eq!(tspans_from_json_clipboard(&json).unwrap()[0].transform, t.transform);
    }

    #[test]
    fn json_clipboard_strips_id() {
        let src = vec![Tspan { id: 42, content: "x".into(),
                               ..Tspan::default_tspan() }];
        let json = tspans_to_json_clipboard(&src);
        // Payload must not leak the source id.
        assert!(!json.contains("\"id\":42"));
        assert!(!json.contains("\"id\": 42"));
    }

    #[test]
    fn json_clipboard_strips_null_overrides() {
        let src = vec![plain("foo")];
        let json = tspans_to_json_clipboard(&src);
        // None fields should be absent from the JSON body, not ": null".
        assert!(!json.contains("null"));
    }

    #[test]
    fn json_clipboard_from_assigns_fresh_ids() {
        let json = r#"{"tspans":[{"content":"a"},{"content":"b"}]}"#;
        let back = tspans_from_json_clipboard(json).unwrap();
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].id, 0);
        assert_eq!(back[1].id, 1);
    }

    #[test]
    fn json_clipboard_from_rejects_bad_payload() {
        assert!(tspans_from_json_clipboard("not json").is_none());
        assert!(tspans_from_json_clipboard(r#"{"not_tspans":[]}"#).is_none());
    }

    #[test]
    fn svg_fragment_roundtrip_preserves_content_and_weight() {
        let src = vec![plain("hello "), bold("world")];
        let svg = tspans_to_svg_fragment(&src);
        assert!(svg.starts_with(
            r#"<text xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" xml:space="preserve">"#
        ), "{svg}");
        assert!(svg.contains("<tspan>hello </tspan>"));
        assert!(svg.contains(r#"<tspan font-weight="bold">world</tspan>"#));
        let back = tspans_from_svg_fragment(&svg).unwrap();
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].content, "hello ");
        assert!(back[0].font_weight.is_none());
        assert_eq!(back[1].content, "world");
        assert_eq!(back[1].font_weight.as_deref(), Some("bold"));
    }

    #[test]
    fn svg_fragment_escapes_and_unescapes_special_chars() {
        let src = vec![plain("< & >")];
        let svg = tspans_to_svg_fragment(&src);
        assert!(svg.contains("&lt; &amp; &gt;"));
        let back = tspans_from_svg_fragment(&svg).unwrap();
        assert_eq!(back[0].content, "< & >");
    }

    #[test]
    fn svg_fragment_from_rejects_missing_text_root() {
        assert!(tspans_from_svg_fragment("<span>hi</span>").is_none());
    }

    #[test]
    fn svg_fragment_text_decoration_round_trip() {
        let mut t = Tspan::default_tspan();
        t.content = "x".into();
        t.text_decoration = Some(vec!["underline".into(), "line-through".into()]);
        let svg = tspans_to_svg_fragment(&[t]);
        let back = tspans_from_svg_fragment(&svg).unwrap();
        let td = back[0].text_decoration.as_ref().unwrap();
        assert!(td.contains(&"underline".to_string()));
        assert!(td.contains(&"line-through".to_string()));
    }

    // ── jas:role wrapper tspan (Phase 1a) ───────────────────────────
    //
    // Paragraph wrapper tspans are tagged with jas:role="paragraph".
    // Phase 1a only persists the role marker through clipboard and
    // document SVG round-trips; paragraph attribute fields and
    // Enter/Backspace edit primitives land in Phase 1b.

    #[test]
    fn default_tspan_has_no_role() {
        assert!(Tspan::default_tspan().jas_role.is_none());
    }

    #[test]
    fn has_no_overrides_false_when_jas_role_set() {
        let mut t = Tspan::default_tspan();
        t.jas_role = Some("paragraph".into());
        assert!(!t.has_no_overrides());
    }

    #[test]
    fn svg_fragment_jas_role_round_trip() {
        let mut t = Tspan::default_tspan();
        t.content = "".into();
        t.jas_role = Some("paragraph".into());
        let svg = tspans_to_svg_fragment(&[t]);
        assert!(svg.contains(r#"jas:role="paragraph""#), "got: {}", svg);
        let back = tspans_from_svg_fragment(&svg).unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].jas_role.as_deref(), Some("paragraph"));
    }

    // ── Phase 3b panel-surface paragraph attrs ──────────────────────

    #[test]
    fn has_no_overrides_false_when_phase3b_attrs_set() {
        let mut t = Tspan::default_tspan();
        t.jas_left_indent = Some(12.0);
        assert!(!t.has_no_overrides());

        let mut t = Tspan::default_tspan();
        t.jas_hyphenate = Some(true);
        assert!(!t.has_no_overrides());

        let mut t = Tspan::default_tspan();
        t.jas_list_style = Some("bullet-disc".into());
        assert!(!t.has_no_overrides());
    }

    // ── Phase 1b1 remaining panel-surface paragraph attrs ──────────

    #[test]
    fn has_no_overrides_false_when_phase1b1_attrs_set() {
        let mut t = Tspan::default_tspan();
        t.text_align = Some("justify".into());
        assert!(!t.has_no_overrides());

        let mut t = Tspan::default_tspan();
        t.text_indent = Some(-12.0);
        assert!(!t.has_no_overrides());

        let mut t = Tspan::default_tspan();
        t.jas_space_before = Some(6.0);
        assert!(!t.has_no_overrides());
    }

    #[test]
    fn svg_fragment_phase1b1_attrs_round_trip() {
        let mut t = Tspan::default_tspan();
        t.content = "".into();
        t.jas_role = Some("paragraph".into());
        t.text_align = Some("justify".into());
        t.text_align_last = Some("center".into());
        t.text_indent = Some(-18.0);
        t.jas_space_before = Some(6.0);
        t.jas_space_after = Some(12.0);
        let svg = tspans_to_svg_fragment(&[t]);
        assert!(svg.contains(r#"text-align="justify""#), "got: {}", svg);
        assert!(svg.contains(r#"text-align-last="center""#));
        assert!(svg.contains(r#"text-indent="-18""#));
        assert!(svg.contains(r#"jas:space-before="6""#));
        assert!(svg.contains(r#"jas:space-after="12""#));
        let back = tspans_from_svg_fragment(&svg).unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].text_align.as_deref(), Some("justify"));
        assert_eq!(back[0].text_align_last.as_deref(), Some("center"));
        assert_eq!(back[0].text_indent, Some(-18.0));
        assert_eq!(back[0].jas_space_before, Some(6.0));
        assert_eq!(back[0].jas_space_after, Some(12.0));
    }

    #[test]
    fn svg_fragment_phase3b_attrs_round_trip() {
        let mut t = Tspan::default_tspan();
        t.content = "".into();
        t.jas_role = Some("paragraph".into());
        t.jas_left_indent = Some(18.0);
        t.jas_right_indent = Some(9.0);
        t.jas_hyphenate = Some(true);
        t.jas_hanging_punctuation = Some(true);
        t.jas_list_style = Some("bullet-disc".into());
        let svg = tspans_to_svg_fragment(&[t]);
        assert!(svg.contains(r#"jas:left-indent="18""#), "got: {}", svg);
        assert!(svg.contains(r#"jas:right-indent="9""#));
        assert!(svg.contains(r#"jas:hyphenate="true""#));
        assert!(svg.contains(r#"jas:hanging-punctuation="true""#));
        assert!(svg.contains(r#"jas:list-style="bullet-disc""#));
        let back = tspans_from_svg_fragment(&svg).unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].jas_left_indent, Some(18.0));
        assert_eq!(back[0].jas_right_indent, Some(9.0));
        assert_eq!(back[0].jas_hyphenate, Some(true));
        assert_eq!(back[0].jas_hanging_punctuation, Some(true));
        assert_eq!(back[0].jas_list_style.as_deref(), Some("bullet-disc"));
    }

    // ── char_to_tspan_pos / Affinity ────────────────────────────────

    #[test]
    fn char_to_tspan_pos_mid_first_tspan() {
        let base = vec![plain("foo"), bold("bar")];
        assert_eq!(char_to_tspan_pos(&base, 1, Affinity::Left), (0, 1));
        assert_eq!(char_to_tspan_pos(&base, 1, Affinity::Right), (0, 1));
    }

    #[test]
    fn char_to_tspan_pos_mid_later_tspan() {
        let base = vec![plain("foo"), bold("bar")];
        // char index 4 = "b|a|r"[1] → (1, 1)
        assert_eq!(char_to_tspan_pos(&base, 4, Affinity::Left), (1, 1));
    }

    #[test]
    fn char_to_tspan_pos_boundary_left_affinity() {
        let base = vec![plain("foo"), bold("bar")];
        // Boundary at char index 3 — Left picks end of tspan 0.
        assert_eq!(char_to_tspan_pos(&base, 3, Affinity::Left), (0, 3));
    }

    #[test]
    fn char_to_tspan_pos_boundary_right_affinity() {
        let base = vec![plain("foo"), bold("bar")];
        // Same boundary — Right picks start of tspan 1.
        assert_eq!(char_to_tspan_pos(&base, 3, Affinity::Right), (1, 0));
    }

    #[test]
    fn char_to_tspan_pos_final_boundary_always_end() {
        let base = vec![plain("foo"), bold("bar")];
        // End of content: both affinities resolve to the end of the last tspan.
        assert_eq!(char_to_tspan_pos(&base, 6, Affinity::Left), (1, 3));
        assert_eq!(char_to_tspan_pos(&base, 6, Affinity::Right), (1, 3));
    }

    #[test]
    fn char_to_tspan_pos_beyond_end_clamps() {
        let base = vec![plain("foo"), bold("bar")];
        assert_eq!(char_to_tspan_pos(&base, 999, Affinity::Left), (1, 3));
    }

    #[test]
    fn char_to_tspan_pos_empty_list() {
        let empty: Vec<Tspan> = vec![];
        assert_eq!(char_to_tspan_pos(&empty, 0, Affinity::Left), (0, 0));
        assert_eq!(char_to_tspan_pos(&empty, 5, Affinity::Left), (0, 0));
    }

    #[test]
    fn char_to_tspan_pos_skips_empty_tspans() {
        // Empty tspan in the middle should be passed through transparently.
        let base = vec![plain("fo"), plain(""), bold("bar")];
        // Boundary between "fo" (idx 0, len 2) and "" (idx 1, len 0):
        // Left stops at (0, 2), Right would fall through to (1, 0).
        assert_eq!(char_to_tspan_pos(&base, 2, Affinity::Left), (0, 2));
        assert_eq!(char_to_tspan_pos(&base, 2, Affinity::Right), (1, 0));
    }

    #[test]
    fn tspan_fill_three_states_merge_and_clipboard() {
        use crate::geometry::element::{Color, Fill};
        let red = TspanFill::Paint(Fill { color: Color::rgb(1.0, 0.0, 0.0), opacity: 0.5 });
        let blue = TspanFill::Paint(Fill { color: Color::rgb(0.0, 0.0, 1.0), opacity: 1.0 });
        let a = Tspan { id: 0, content: "a".into(), fill: None, ..Tspan::default_tspan() };
        let b = Tspan { id: 1, content: "b".into(), fill: Some(TspanFill::None), ..Tspan::default_tspan() };
        let c = Tspan { id: 2, content: "c".into(), fill: Some(red), ..Tspan::default_tspan() };
        let d = Tspan { id: 3, content: "d".into(), fill: Some(blue), ..Tspan::default_tspan() };
        let e = Tspan { id: 4, content: "e".into(), fill: Some(blue), ..Tspan::default_tspan() };
        assert!(!b.has_no_overrides());
        assert!(!c.has_no_overrides());
        // Adjacent tspans with distinct fill states stay separate; equal fills merge.
        let merged = merge(&[a.clone(), b.clone(), c.clone(), d.clone(), e]);
        assert_eq!(merged.len(), 4);
        assert_eq!(merged[0].fill, None);
        assert_eq!(merged[1].fill, Some(TspanFill::None));
        assert_eq!(merged[2].fill, Some(red));
        assert_eq!(merged[3].content, "de");
        assert_eq!(merged[3].fill, Some(blue));
        // merge_tspan_overrides copies fill.
        let mut target = a.clone();
        merge_tspan_overrides(&mut target, &c);
        assert_eq!(target.fill, Some(red));
        // Clipboard JSON round-trips all three states without collapsing "none" to null.
        let json = tspans_to_json_clipboard(&[a, b, c]);
        let back = tspans_from_json_clipboard(&json).expect("clipboard json");
        assert_eq!(back.len(), 3);
        assert_eq!(back[0].fill, None);
        assert_eq!(back[1].fill, Some(TspanFill::None));
        assert_eq!(back[2].fill, Some(red));
    }
}

/// Parse a CSS length string in `pt` and return the numeric value, or
/// `None` if the string is empty or has an unsupported unit. Used by
/// the Character panel read-back for `line-height` and the numeric
/// branch of `baseline-shift`.
pub fn parse_pt(s: &str) -> Option<f64> {
    let s = s.trim();
    let rest = s.strip_suffix("pt").unwrap_or(s);
    rest.parse::<f64>().ok()
}

/// Parse a CSS letter-spacing value in `em`. Returns the value in
/// 1/1000 em (panel units), or None if unparseable.
pub fn parse_em_as_thousandths(s: &str) -> Option<f64> {
    let s = s.trim();
    let rest = s.strip_suffix("em").unwrap_or(s);
    rest.parse::<f64>().ok().map(|v| v * 1000.0)
}

/// Parse a kerning in 1/1000 em. Empty and the words `Auto`, `Optical` and
/// `Metrics` (in any case) add nothing: the font's own kerning is drawn anyway.
pub fn parse_kerning(s: &str) -> Option<f64> {
    let word = s.trim();
    if word.is_empty() || ["auto", "optical", "metrics"].iter().any(|w| word.eq_ignore_ascii_case(w)) {
        return Some(0.0);
    }
    parse_em_as_thousandths(word)
}

// ⭐ ROW DU: moved here from `workspace::app_state`, where it was gated behind
// `feature = "web"` -- a PURE tspan/element helper that had nothing to do with
// app state and everything to do with this module. The tool seam needs it on
// the native lane, and the honest fix is to file it where it belongs rather
// than to un-gate the web app around it.
/// Drop any tspan override field that matches the parent element's
/// effective value (TSPAN.md "Character attribute writes (from
/// panels)" step 3). After this pass, the tspan only retains
/// overrides whose stored value actually differs from what the
/// element would render on its own; `merge` can then collapse
/// same-override neighbours more aggressively.
///
/// Only covers the same 13 attributes the apply pipelines emit;
/// fields that don't originate from Character-panel writes
/// (style_name, dx, fractional widths, kerning-mode,
/// text-rendering, transform) are left untouched. No Break is no attribute
/// of a text, so a piece says it or nothing.
pub fn identity_omit_tspan(
    t: &mut Tspan,
    elem: &crate::geometry::element::Element,
) {
    use crate::geometry::element::Element;
    let (elem_fill, elem_stroke, ff, fs, fw, fst, td, tt, fv, xl, rot, lh, ls, bs, aa, kern, scales) = match elem {
        Element::Text(te) => (
            te.fill,
            te.stroke,
            &te.font_family, te.font_size,
            &te.font_weight, &te.font_style,
            &te.text_decoration, &te.text_transform, &te.font_variant,
            &te.xml_lang, &te.rotate,
            &te.line_height, &te.letter_spacing, &te.baseline_shift,
            &te.aa_mode, &te.kerning, [&te.horizontal_scale, &te.vertical_scale],
        ),
        Element::TextPath(tp) => (
            tp.fill,
            tp.stroke,
            &tp.font_family, tp.font_size,
            &tp.font_weight, &tp.font_style,
            &tp.text_decoration, &tp.text_transform, &tp.font_variant,
            &tp.xml_lang, &tp.rotate,
            &tp.line_height, &tp.letter_spacing, &tp.baseline_shift,
            &tp.aa_mode, &tp.kerning, [&tp.horizontal_scale, &tp.vertical_scale],
        ),
        _ => return,
    };
    if t.jas_no_break == Some(false) {
        t.jas_no_break = None;
    }
    if t.fill.is_some() && t.effective_fill(&elem_fill) == elem_fill {
        t.fill = None;
    }
    if t.stroke.is_some() && t.effective_stroke(&elem_stroke) == elem_stroke {
        t.stroke = None;
    }
    if t.font_family.as_deref() == Some(ff.as_str()) {
        t.font_family = None;
    }
    if let Some(v) = t.font_size
        && (v - fs).abs() < 1e-6 { t.font_size = None; }
    if t.font_weight.as_deref() == Some(fw.as_str()) {
        t.font_weight = None;
    }
    if t.font_style.as_deref() == Some(fst.as_str()) {
        t.font_style = None;
    }
    // text-decoration: compare sorted parsed sets so "" and "none"
    // collapse, and "underline line-through" == "line-through underline".
    if let Some(parts) = &t.text_decoration {
        let mut a: Vec<&str> = parts.iter().map(String::as_str).collect();
        a.sort();
        let mut b: Vec<&str> = td.split_whitespace().filter(|p| *p != "none").collect();
        b.sort();
        if a == b { t.text_decoration = None; }
    }
    if t.text_transform.as_deref() == Some(tt.as_str()) {
        t.text_transform = None;
    }
    if t.font_variant.as_deref() == Some(fv.as_str()) {
        t.font_variant = None;
    }
    if t.xml_lang.as_deref() == Some(xl.as_str()) {
        t.xml_lang = None;
    }
    // rotate: element stores as string (e.g. "45"); tspan as f64.
    if let Some(v) = t.rotate {
        let elem_rot = rot.parse::<f64>().unwrap_or(0.0);
        if (v - elem_rot).abs() < 1e-6 { t.rotate = None; }
    }
    // line_height: element as "14.4pt" string; tspan as f64 (pt).
    if let Some(v) = t.line_height {
        // Empty element line_height = Auto = 120% of font_size.
        let elem_lh = parse_pt(lh).unwrap_or(fs * 1.2);
        if (v - elem_lh).abs() < 1e-6 { t.line_height = None; }
    }
    // letter_spacing: element as "0.025em"; tspan as f64 (em).
    if let Some(v) = t.letter_spacing {
        let elem_ls = parse_em_as_thousandths(ls).map(|n| n / 1000.0).unwrap_or(0.0);
        if (v - elem_ls).abs() < 1e-6 { t.letter_spacing = None; }
    }
    // baseline_shift numeric: element string may be "super" / "sub"
    // or a pt value. We can only collapse numeric values.
    // A piece that stands by itself (`jas_script`) says the same only where it
    // would stand in the same place at the same size without it.
    match t.jas_script.as_deref() {
        Some(word @ ("super" | "sub")) => {
            t.baseline_shift = t.baseline_shift.filter(|v| *v != 0.0);
            if word == bs && t.font_size.is_none() && t.baseline_shift.is_none() { t.jas_script = None; }
        }
        Some("none") => {
            t.baseline_shift = t.baseline_shift.filter(|v| *v != 0.0);
            let own = t.baseline_shift.unwrap_or(0.0);
            if bs.is_empty() {
                t.jas_script = None;
            } else if parse_pt(bs).is_some_and(|n| (own - n).abs() < 1e-6) {
                t.jas_script = None;
                t.baseline_shift = None;
            }
        }
        _ => if let Some(v) = t.baseline_shift {
            if let Some(elem_bs) = parse_pt(bs) {
                if (v - elem_bs).abs() < 1e-6 { t.baseline_shift = None; }
            } else if bs.is_empty() && v == 0.0 {
                t.baseline_shift = None;
            }
        },
    }
    let auto = |k: &str| if k == "Auto" { String::new() } else { k.to_string() };
    if t.jas_kerning_mode.as_deref().is_some_and(|k| auto(k) == auto(kern)) {
        t.jas_kerning_mode = None;
    }
    for (own, text) in [&mut t.horizontal_scale, &mut t.vertical_scale].into_iter().zip(scales) {
        let text = if text.is_empty() { Some(100.0) } else { text.trim().parse::<f64>().ok() };
        if own.zip(text).is_some_and(|(a, b)| (a - b).abs() < 1e-6) { *own = None; }
    }
    // jas_aa_mode: element aa_mode "Sharp" / "" both mean inherit.
    if let Some(v) = &t.jas_aa_mode {
        let elem_aa = if aa == "Sharp" { "" } else { aa.as_str() };
        if v == elem_aa {
            t.jas_aa_mode = None;
        }
    }
}
