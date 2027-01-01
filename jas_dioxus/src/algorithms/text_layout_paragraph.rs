//! Build [`ParagraphSegment`] lists from a Text/TextPath's `tspans`.
//!
//! A `tspan` whose `jas_role == "paragraph"` is a paragraph wrapper:
//! it carries the per-paragraph attribute set (indent, space, list
//! style, alignment) but no text content. The body tspans that
//! follow it (until the next wrapper or end) make up that paragraph.
//!
//! Phase 5: produces segments for the rendering pipeline so
//! `text_layout::layout_with_paragraphs` can apply each paragraph's
//! constraints. When the element has no wrapper tspans the entire
//! content collapses to a single default segment — equivalent to
//! the old wrapper-unaware layout.

use crate::algorithms::text_layout::{ParagraphSegment, TextAlign};
use crate::geometry::tspan::Tspan;

/// Gap between marker and text per PARAGRAPH.md §Marker rendering.
/// Stored on each ParagraphSegment so future variants (e.g. wider
/// markers like "iii.") could override the constant per item.
pub const MARKER_GAP_PT: f64 = 12.0;

/// The literal glyph string that renders as the marker for the
/// given `jas:list-style` value at counter index `counter` (1-based).
/// `bullet-*` styles ignore the counter; `num-*` styles format it
/// per the §Bullets and numbered lists enumeration. Unknown styles
/// return an empty string so the renderer skips drawing.
pub fn marker_text(list_style: &str, counter: usize) -> String {
    match list_style {
        "bullet-disc" => "\u{2022}".into(),         // •
        "bullet-open-circle" => "\u{25CB}".into(),  // ○
        "bullet-square" => "\u{25A0}".into(),       // ■
        "bullet-open-square" => "\u{25A1}".into(),  // □
        "bullet-dash" => "\u{2013}".into(),         // –
        "bullet-check" => "\u{2713}".into(),        // ✓
        "num-decimal" => format!("{}.", counter),
        "num-lower-alpha" => format!("{}.", to_alpha(counter, false)),
        "num-upper-alpha" => format!("{}.", to_alpha(counter, true)),
        "num-lower-roman" => format!("{}.", to_roman(counter, false)),
        "num-upper-roman" => format!("{}.", to_roman(counter, true)),
        _ => String::new(),
    }
}

/// 1 → "a", 2 → "b", ... 26 → "z", 27 → "aa", 28 → "ab", ...
/// Spreadsheet-style base-26 with no zero digit. `upper` capitalises.
pub fn to_alpha(mut n: usize, upper: bool) -> String {
    if n == 0 { return String::new(); }
    let base = if upper { b'A' } else { b'a' };
    let mut buf = Vec::new();
    while n > 0 {
        n -= 1;
        buf.push(base + (n % 26) as u8);
        n /= 26;
    }
    buf.reverse();
    String::from_utf8(buf).unwrap_or_default()
}

/// 1 → "i", 4 → "iv", 9 → "ix", 1990 → "mcmxc", etc. Numbers above
/// 3999 collapse to "(N)" since standard Roman tops out at MMMCMXCIX.
pub fn to_roman(mut n: usize, upper: bool) -> String {
    if n == 0 { return String::new(); }
    if n > 3999 { return format!("({})", n); }
    const PAIRS: &[(usize, &str, &str)] = &[
        (1000, "M", "m"),  (900, "CM", "cm"),
        (500, "D", "d"),   (400, "CD", "cd"),
        (100, "C", "c"),   (90, "XC", "xc"),
        (50, "L", "l"),    (40, "XL", "xl"),
        (10, "X", "x"),    (9, "IX", "ix"),
        (5, "V", "v"),     (4, "IV", "iv"),
        (1, "I", "i"),
    ];
    let mut out = String::new();
    for &(v, u, l) in PAIRS {
        while n >= v {
            out.push_str(if upper { u } else { l });
            n -= v;
        }
    }
    out
}

/// Compute the 1-based counter for each numbered-list paragraph in
/// `segs`, in order. Bullet and non-list paragraphs get 0 (the
/// renderer ignores the counter for them). Per PARAGRAPH.md
/// §Counter run rule: consecutive paragraphs with the same `num-*`
/// list style continue counting; a different style or a bullet /
/// no-style paragraph breaks the run, and the next `num-*` paragraph
/// starts again at 1 (even if the same style as before the break).
pub fn compute_counters(segs: &[ParagraphSegment]) -> Vec<usize> {
    let mut counters = Vec::with_capacity(segs.len());
    let mut prev_num: Option<&str> = None;
    let mut current: usize = 0;
    for seg in segs {
        match seg.list_style.as_deref() {
            Some(style) if style.starts_with("num-") => {
                if prev_num == Some(style) {
                    current += 1;
                } else {
                    current = 1;
                }
                counters.push(current);
                prev_num = Some(style);
            }
            _ => {
                counters.push(0);
                prev_num = None;
                current = 0;
            }
        }
    }
    counters
}

/// Build a list of paragraph segments from `tspans`. The segments
/// are ordered by char position, half-open, and cover every char in
/// `content` exactly once. Each wrapper's pt-valued indent / space
/// attributes are passed through verbatim — the renderer's px units
/// happen to equal pt for the canvas coordinate space, so no
/// conversion is needed at this boundary.
///
/// `is_area` mirrors the area-vs-point decision in PARAGRAPH.md
/// §Text-kind gating: the four `JUSTIFY_*` modes only apply to
/// area text. For point text we coerce them to `Left` so the
/// renderer doesn't try to justify a single-line caret.
pub fn build_segments_from_text(
    tspans: &[Tspan],
    content: &str,
    is_area: bool,
) -> Vec<ParagraphSegment> {
    build_segments_inner(tspans, None, content, is_area)
}

/// Like [`build_segments_from_text`], but counts each tspan's displayed
/// character count from `shown` (after case transforms such as `"ß"` -> `"SS"`)
/// so paragraph boundaries align with `content`.
pub fn build_segments_from_shown(
    tspans: &[Tspan],
    shown: &[String],
    content: &str,
    is_area: bool,
) -> Vec<ParagraphSegment> {
    build_segments_inner(tspans, Some(shown), content, is_area)
}

fn build_segments_inner(
    tspans: &[Tspan],
    shown: Option<&[String]>,
    content: &str,
    is_area: bool,
) -> Vec<ParagraphSegment> {
    let total_chars = content.chars().count();
    let mut segs: Vec<ParagraphSegment> = Vec::new();
    let mut cursor = 0usize;
    // Find every wrapper and the run of body chars that follows.
    // Track "current open segment" so multiple body tspans inside
    // one paragraph collapse into a single segment.
    let mut current: Option<ParagraphSegment> = None;
    // The letters with No Break. Only area text has lines to break.
    let mut no_break: Vec<(usize, usize)> = Vec::new();
    for (ti, t) in tspans.iter().enumerate() {
        let body_chars = shown
            .and_then(|s| s.get(ti))
            .map_or_else(|| t.content.chars().count(), |s| s.chars().count());
        if t.jas_role.as_deref() == Some("paragraph") {
            // Close the previous open segment at the current cursor.
            if let Some(mut seg) = current.take() {
                seg.char_end = cursor;
                if seg.char_end > seg.char_start {
                    segs.push(seg);
                }
            }
            // Open a new one. Phase 6 carries jas:list-style through
            // so the renderer can draw the marker and the layout can
            // shift the text by marker_gap. Phase 7 carries
            // jas:hanging-punctuation so layout can offset hanging
            // chars at line edges.
            let list_style = t.jas_list_style.clone();
            let marker_gap = if list_style.is_some() { MARKER_GAP_PT } else { 0.0 };
            let text_align = text_align_from(t.text_align.as_deref(), is_area);
            let last_line_align = last_line_align_from(
                t.text_align_last.as_deref(),
                text_align,
                is_area,
            );
            current = Some(ParagraphSegment {
                char_start: cursor,
                char_end: cursor,
                left_indent: t.jas_left_indent.unwrap_or(0.0),
                right_indent: t.jas_right_indent.unwrap_or(0.0),
                first_line_indent: t.text_indent.unwrap_or(0.0),
                space_before: t.jas_space_before.unwrap_or(0.0),
                space_after: t.jas_space_after.unwrap_or(0.0),
                text_align,
                list_style,
                marker_gap,
                hanging_punctuation: t.jas_hanging_punctuation.unwrap_or(false),
                word_spacing_min: t.jas_word_spacing_min.unwrap_or(80.0),
                word_spacing_desired: t.jas_word_spacing_desired.unwrap_or(100.0),
                word_spacing_max: t.jas_word_spacing_max.unwrap_or(133.0),
                last_line_align,
                hyphenate: t.jas_hyphenate.unwrap_or(false),
                // Defaults match the Hyphenation dialog professional
                // illustration / page-layout applications ship with:
                // 6 / 2 / 2. The previous 3 / 1 / 1 was loose
                // enough that the sample pattern set produced "T-rump"
                // (matching ".un1" / "1ru" patterns at min_before=1).
                hyphenate_min_word: t.jas_hyphenate_min_word.unwrap_or(6.0) as usize,
                hyphenate_min_before: t.jas_hyphenate_min_before.unwrap_or(2.0) as usize,
                hyphenate_min_after: t.jas_hyphenate_min_after.unwrap_or(2.0) as usize,
                hyphenate_bias: t.jas_hyphenate_bias.unwrap_or(0.0) as u8,
                // Capitalized words (proper nouns: "Trump", "London")
                // are excluded from hyphenation by default, mirroring
                // professional illustration, page-layout and word
                // processing applications — even with a real
                // pattern dictionary, breaking proper nouns reads
                // poorly to most readers.
                hyphenate_capitalized: t.jas_hyphenate_capitalized.unwrap_or(false),
                no_break: Vec::new(),
            });
        } else {
            if is_area && t.jas_no_break == Some(true) && body_chars > 0 {
                no_break.push((cursor, cursor + body_chars));
            }
            cursor += body_chars;
        }
    }
    // Close any pending wrapper. Keep a single empty wrapper when the whole
    // text has no characters so an empty centred/right/indented/bulleted text
    // still places its caret where the first letter will go.
    if let Some(mut seg) = current.take() {
        seg.char_end = cursor.min(total_chars);
        if seg.char_end > seg.char_start || (segs.is_empty() && total_chars == 0) {
            segs.push(seg);
        }
    }
    // Letters before the first marker are a paragraph without attributes.
    let first = segs.first().map_or(total_chars, |s| s.char_start);
    if no_break.first().is_some_and(|&(a, _)| a < first) {
        segs.insert(0, ParagraphSegment { char_end: first, ..Default::default() });
    }
    for seg in &mut segs {
        seg.no_break = no_break.iter().copied()
            .filter(|&(a, b)| a < seg.char_end && b > seg.char_start).collect();
    }
    segs
}

/// Map the wrapper tspan's `text-align` string to a `TextAlign`.
/// Phase 5 added `left` / `center` / `right`; Phase 10 promotes
/// `justify` to [`TextAlign::Justify`] for area text. Point text
/// and text-on-path coerce `justify` back to `Left` because there's
/// no usable line width to fill.
fn text_align_from(value: Option<&str>, is_area: bool) -> TextAlign {
    match value {
        Some("center") => TextAlign::Center,
        Some("right") => TextAlign::Right,
        Some("justify") if is_area => TextAlign::Justify,
        _ => TextAlign::Left,
    }
}

/// Map the wrapper tspan's `text-align-last` string to the
/// alignment used for the *last* line of a justified paragraph.
/// `JUSTIFY_ALL` ⇒ `Justify` (last line stretched to both edges);
/// `JUSTIFY_LEFT` ⇒ `Left`; etc. When the paragraph isn't
/// justified the field is ignored — the segment carries
/// [`TextAlign::Left`] as a benign default.
fn last_line_align_from(
    value: Option<&str>,
    base_align: TextAlign,
    is_area: bool,
) -> TextAlign {
    if base_align != TextAlign::Justify || !is_area {
        return TextAlign::Left;
    }
    match value {
        Some("center") => TextAlign::Center,
        Some("right") => TextAlign::Right,
        Some("justify") => TextAlign::Justify,
        _ => TextAlign::Left,
    }
}


/// One list marker to draw: the layout line it sits on, its glyph text, and
/// its x offset from the element's x (the paragraph's left indent).
#[derive(Debug, Clone, PartialEq)]
pub struct ListMarker {
    pub line: usize,
    pub text: String,
    pub indent: f64,
}

/// The list markers a laid-out text draws, PARAGRAPH.md's law, shared by the
/// legacy renderer (`canvas/render.rs`) and the native walk
/// (`painter/element_render.rs`), so the two cannot disagree. A line starts a
/// paragraph when the line before it ended at a hard break, or when it is a
/// non-empty segment's first line: a paragraph is a wrapper tspan (flask
/// section 443, ruled in jas section 444), and a soft wrap starts nothing.
/// Consecutive paragraphs of the same `num-*` style count up from 1; a
/// different style, a bullet or no style resets the run.
pub fn list_marker_paragraphs(
    layout: &crate::algorithms::text_layout::TextLayout,
    segments: &[ParagraphSegment],
) -> Vec<ListMarker> {
    let owner = |at: usize| segments.iter().position(|s| s.char_start <= at && at < s.char_end);
    let mut starts: Vec<(usize, Option<String>, f64)> = Vec::new();
    let mut after_break = true;
    for (li, line) in layout.lines.iter().enumerate() {
        let opens_segment = segments.iter().any(|s| s.char_end > s.char_start && s.char_start == line.start);
        if after_break || opens_segment {
            let (style, indent) = owner(line.start)
                .map_or((None, 0.0), |si| (segments[si].list_style.clone(), segments[si].left_indent));
            starts.push((li, style, indent));
        }
        after_break = line.hard_break;
    }
    let mut out = Vec::new();
    let mut prev_num: Option<String> = None;
    let mut counter = 0usize;
    for (li, style, indent) in starts {
        let n = match style.as_deref() {
            Some(st) if st.starts_with("num-") => {
                counter = if prev_num.as_deref() == Some(st) { counter + 1 } else { 1 };
                prev_num = Some(st.to_string());
                counter
            }
            _ => {
                prev_num = None;
                counter = 0;
                0
            }
        };
        let Some(st) = style.filter(|st| !st.is_empty()) else { continue };
        let text = marker_text(&st, n);
        if text.is_empty() { continue; }
        out.push(ListMarker { line: li, text, indent });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::tspan::Tspan;

    fn wrapper(left: f64, right: f64, fli: f64, sb: f64, sa: f64, ta: Option<&str>) -> Tspan {
        Tspan {
            id: 0, content: String::new(),
            jas_role: Some("paragraph".into()),
            jas_left_indent: if left == 0.0 { None } else { Some(left) },
            jas_right_indent: if right == 0.0 { None } else { Some(right) },
            text_indent: if fli == 0.0 { None } else { Some(fli) },
            jas_space_before: if sb == 0.0 { None } else { Some(sb) },
            jas_space_after: if sa == 0.0 { None } else { Some(sa) },
            text_align: ta.map(String::from),
            ..Default::default()
        }
    }

    fn body(content: &str) -> Tspan {
        Tspan { id: 0, content: content.into(), ..Default::default() }
    }

    #[test]
    fn no_wrapper_yields_no_segments() {
        let segs = build_segments_from_text(&[body("hello")], "hello", true);
        assert!(segs.is_empty());
    }

    #[test]
    fn empty_wrapper_then_body_covers_full_content() {
        // The Paragraph panel apply pipeline inserts an empty wrapper
        // tspan before existing content. The segment must cover the
        // body's char range so the layout's effective slice equals
        // the rendered content — without this, area-text wrapping
        // collapses to a single line the moment any panel control is
        // clicked. Regression test for the "click align-left makes
        // all text one line" report.
        let segs = build_segments_from_text(
            &[wrapper(0.0, 0.0, 0.0, 0.0, 0.0, None), body("hello world")],
            "hello world", true);
        assert_eq!(segs.len(), 1, "expected one segment for [empty wrapper, body]");
        assert_eq!(segs[0].char_start, 0);
        assert_eq!(segs[0].char_end, 11);
        assert_eq!(segs[0].text_align, TextAlign::Left);
    }

    #[test]
    fn single_wrapper_covers_the_content() {
        let segs = build_segments_from_text(
            &[wrapper(12.0, 0.0, 0.0, 0.0, 0.0, None), body("hello")],
            "hello", true);
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].char_start, 0);
        assert_eq!(segs[0].char_end, 5);
        assert_eq!(segs[0].left_indent, 12.0);
    }

    #[test]
    fn two_wrappers_split_content() {
        let segs = build_segments_from_text(
            &[
                wrapper(0.0, 0.0, 0.0, 0.0, 0.0, None), body("ab"),
                wrapper(0.0, 0.0, 0.0, 6.0, 0.0, Some("center")), body("cde"),
            ],
            "abcde", true);
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].char_start, 0);
        assert_eq!(segs[0].char_end, 2);
        assert_eq!(segs[1].char_start, 2);
        assert_eq!(segs[1].char_end, 5);
        assert_eq!(segs[1].space_before, 6.0);
        assert_eq!(segs[1].text_align, TextAlign::Center);
    }

    #[test]
    fn justify_promoted_to_justify_for_area_text() {
        // Phase 10: justify maps to TextAlign::Justify for area text
        // (point text still falls back to Left — see test below).
        let segs = build_segments_from_text(
            &[wrapper(0.0, 0.0, 0.0, 0.0, 0.0, Some("justify")), body("x")],
            "x", true);
        assert_eq!(segs[0].text_align, TextAlign::Justify);
    }

    #[test]
    fn justify_point_text_still_falls_back_to_left() {
        let segs = build_segments_from_text(
            &[wrapper(0.0, 0.0, 0.0, 0.0, 0.0, Some("justify")), body("x")],
            "x", false);
        assert_eq!(segs[0].text_align, TextAlign::Left);
    }

    #[test]
    fn point_text_alignment_falls_back_to_left() {
        // ⚠️ UPDATED 2026-09-26: `TextElem::text_anchor` NOW EXISTS. The
        // SVG codec reads and writes `text-anchor`, and every renderer and
        // the bounds apply it through `TextElem::anchor_shift`, which is the
        // channel. What this arm pins is unchanged and still true: the
        // PARAGRAPH WRAPPER's `text-align` is not the anchor, and the layout
        // does not turn it into one. The Paragraph panel writes the anchor
        // onto the <text> (2026-10-01, `paragraph_host::apply_to_selection`;
        // vector `test_fixtures/paragraph_apply/text_anchor.json`).
        //
        // The record below is the 2026-09-19 reading, kept as measured.
        // ⛔ POINT-TEXT ALIGNMENT WAS UNIMPLEMENTED, AND THERE WAS NO
        // COMPENSATING CHANNEL. `PARAGRAPH.md` §Storage maps it to
        // `text-anchor` on the `<text>` element (ALIGN_LEFT → start ·
        // CENTER → middle · RIGHT → end, "paragraph wrapper not used for
        // anchor"). That attribute existed NOWHERE — measured 2026-09-19,
        // each count against a live control:
        //
        //   `text_anchor` in the crate   3 files, ALL PROSE (two doc
        //                                comments and this one)
        //                                control: `text_align` → 13 files
        //   element model                0   (geometry/element.rs)
        //   SVG codec                    0   control: `text-align` → 8
        //                                    in that same file
        //   painter / canvas             0
        //   reference · Swift            0 files each
        //
        // ⚠️ THIS COMMENT PREVIOUSLY SAID the anchor was "set elsewhere"
        // and that "the renderer's text_anchor channel takes over". Both
        // were false, and a test that PINS a gap must not carry a
        // qualifier that dissolves it — the next reader meets the comment
        // and concludes the limitation is already handled. Corrected on
        // the helm's ruling of 2026-09-19.
        let segs = build_segments_from_text(
            &[wrapper(0.0, 0.0, 0.0, 0.0, 0.0, Some("center")), body("x")],
            "x", false);
        // So this arm pins what the code DOES, not what the spec says:
        // center round-trips through `TextAlign::Center` and the apply
        // writes the wrapper's `text-align`, which is the AREA-text
        // storage the spec explicitly says is not the anchor. The
        // implementation is a PRICED NODE (helm, 2026-09-19) spanning the
        // element model, the codec and all three implementations, with the
        // three-row mapping above as its oracle and a codec round-trip arm,
        // since that is where the gap would hide again.
        assert_eq!(segs[0].text_align, TextAlign::Center);
    }

    // ── Phase 6: list markers + counter run rule ──────────────

    fn list_wrapper(style: &str) -> Tspan {
        Tspan {
            id: 0, content: String::new(),
            jas_role: Some("paragraph".into()),
            jas_list_style: Some(style.into()),
            ..Default::default()
        }
    }

    #[test]
    fn marker_text_bullets() {
        assert_eq!(marker_text("bullet-disc", 1), "\u{2022}");
        assert_eq!(marker_text("bullet-open-circle", 99), "\u{25CB}");
        assert_eq!(marker_text("bullet-square", 1), "\u{25A0}");
        assert_eq!(marker_text("bullet-open-square", 1), "\u{25A1}");
        assert_eq!(marker_text("bullet-dash", 1), "\u{2013}");
        assert_eq!(marker_text("bullet-check", 1), "\u{2713}");
    }

    #[test]
    fn marker_text_decimal() {
        assert_eq!(marker_text("num-decimal", 1), "1.");
        assert_eq!(marker_text("num-decimal", 42), "42.");
    }

    #[test]
    fn marker_text_alpha() {
        assert_eq!(marker_text("num-lower-alpha", 1), "a.");
        assert_eq!(marker_text("num-lower-alpha", 26), "z.");
        assert_eq!(marker_text("num-lower-alpha", 27), "aa.");
        assert_eq!(marker_text("num-upper-alpha", 28), "AB.");
    }

    #[test]
    fn marker_text_roman() {
        assert_eq!(marker_text("num-lower-roman", 1), "i.");
        assert_eq!(marker_text("num-lower-roman", 4), "iv.");
        assert_eq!(marker_text("num-lower-roman", 9), "ix.");
        assert_eq!(marker_text("num-upper-roman", 1990), "MCMXC.");
    }

    #[test]
    fn marker_text_unknown_style_returns_empty() {
        assert_eq!(marker_text("invented-style", 1), "");
    }

    #[test]
    fn list_segment_carries_style_and_marker_gap() {
        let segs = build_segments_from_text(
            &[list_wrapper("bullet-disc"), body("hello")],
            "hello", true);
        assert_eq!(segs[0].list_style.as_deref(), Some("bullet-disc"));
        assert_eq!(segs[0].marker_gap, MARKER_GAP_PT);
    }

    #[test]
    fn non_list_segment_has_no_marker_gap() {
        let segs = build_segments_from_text(
            &[wrapper(0.0, 0.0, 0.0, 0.0, 0.0, None), body("hi")],
            "hi", true);
        assert_eq!(segs[0].list_style, None);
        assert_eq!(segs[0].marker_gap, 0.0);
    }

    #[test]
    fn compute_counters_consecutive_decimal_run() {
        let segs = vec![
            ParagraphSegment { list_style: Some("num-decimal".into()), ..Default::default() },
            ParagraphSegment { list_style: Some("num-decimal".into()), ..Default::default() },
            ParagraphSegment { list_style: Some("num-decimal".into()), ..Default::default() },
        ];
        let counters = compute_counters(&segs);
        assert_eq!(counters, vec![1, 2, 3]);
    }

    #[test]
    fn compute_counters_bullet_breaks_run() {
        let segs = vec![
            ParagraphSegment { list_style: Some("num-decimal".into()), ..Default::default() },
            ParagraphSegment { list_style: Some("num-decimal".into()), ..Default::default() },
            ParagraphSegment { list_style: Some("bullet-disc".into()), ..Default::default() },
            ParagraphSegment { list_style: Some("num-decimal".into()), ..Default::default() },
        ];
        let counters = compute_counters(&segs);
        assert_eq!(counters, vec![1, 2, 0, 1]);
    }

    #[test]
    fn compute_counters_different_num_style_resets() {
        let segs = vec![
            ParagraphSegment { list_style: Some("num-decimal".into()), ..Default::default() },
            ParagraphSegment { list_style: Some("num-decimal".into()), ..Default::default() },
            ParagraphSegment { list_style: Some("num-lower-alpha".into()), ..Default::default() },
            ParagraphSegment { list_style: Some("num-lower-alpha".into()), ..Default::default() },
        ];
        let counters = compute_counters(&segs);
        assert_eq!(counters, vec![1, 2, 1, 2]);
    }

    #[test]
    fn compute_counters_no_style_breaks_run() {
        let segs = vec![
            ParagraphSegment { list_style: Some("num-decimal".into()), ..Default::default() },
            ParagraphSegment { list_style: None, ..Default::default() },
            ParagraphSegment { list_style: Some("num-decimal".into()), ..Default::default() },
        ];
        let counters = compute_counters(&segs);
        assert_eq!(counters, vec![1, 0, 1]);
    }

    // ── NODE 30 (jas section 444): a wrapper starts a paragraph ──────────
    // jas's four Swift arms, ported: two wrappers -> 1. 2.; a hard break in
    // one wrapper -> 1. 2.; a soft wrap -> one marker; num, bullet, num ->
    // 1. bullet 1.

    fn markers_of(tspans: &[Tspan], max_w: f64) -> Vec<(usize, String)> {
        let content: String = tspans.iter().map(|t| t.content.as_str()).collect();
        let segs = build_segments_from_text(tspans, &content, true);
        let measure = |s: &str| s.chars().count() as f64 * 10.0;
        let layout = crate::algorithms::text_layout::layout_with_paragraphs(&content, max_w, 20.0, &segs, &measure);
        list_marker_paragraphs(&layout, &segs).into_iter().map(|m| (m.line, m.text)).collect()
    }

    #[test]
    fn two_wrappers_are_two_numbered_paragraphs() {
        let m = markers_of(&[list_wrapper("num-decimal"), body("ab"), list_wrapper("num-decimal"), body("cd")], 1000.0);
        assert_eq!(m.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(),
                   vec![marker_text("num-decimal", 1).as_str(), marker_text("num-decimal", 2).as_str()], "{m:?}");
        assert!(m[1].0 > m[0].0, "the second marker on a later line: {m:?}");
    }

    #[test]
    fn a_hard_break_in_one_wrapper_is_two_numbered_paragraphs() {
        let m = markers_of(&[list_wrapper("num-decimal"), body("ab\ncd")], 1000.0);
        assert_eq!(m.iter().map(|x| x.1.clone()).collect::<Vec<_>>(),
                   vec![marker_text("num-decimal", 1), marker_text("num-decimal", 2)], "{m:?}");
    }

    #[test]
    fn a_soft_wrap_starts_no_paragraph() {
        let m = markers_of(&[list_wrapper("num-decimal"), body("aaaa bbbb cccc")], 60.0);
        assert_eq!(m.len(), 1, "one paragraph, however many lines: {m:?}");
    }

    #[test]
    fn a_bullet_between_restarts_the_count() {
        let m = markers_of(&[list_wrapper("num-decimal"), body("a"), list_wrapper("bullet-disc"), body("b"),
                             list_wrapper("num-decimal"), body("c")], 1000.0);
        assert_eq!(m.iter().map(|x| x.1.clone()).collect::<Vec<_>>(),
                   vec![marker_text("num-decimal", 1), marker_text("bullet-disc", 0), marker_text("num-decimal", 1)], "{m:?}");
    }

    /// `text_session/no_break_lines.json`: where lines end when letters have
    /// No Break, from the pieces of an area text to its lines.
    #[test]
    fn no_line_ends_between_letters_with_no_break() {
        use crate::algorithms::text_layout::layout_with_paragraphs;
        let data: serde_json::Value = serde_json::from_str(
            include_str!(concat!("../../../test_fixtures/", "text_session/no_break_lines.json"))).unwrap();
        let cases = data["cases"].as_array().unwrap();
        assert!(cases.len() >= 18);
        let mut wrong = vec![];
        for c in cases {
            let tspans: Vec<Tspan> = c["pieces"].as_array().unwrap().iter().map(|p| match p.get("marker") {
                Some(m) => Tspan {
                    jas_role: Some("paragraph".into()),
                    text_align: m["align"].as_str().map(String::from),
                    jas_hyphenate: m["hyphenate"].as_bool(),
                    ..Tspan::default_tspan()
                },
                None => Tspan {
                    content: p["text"].as_str().unwrap().into(),
                    jas_no_break: p["held"].as_bool(),
                    ..Tspan::default_tspan()
                },
            }).collect();
            let content: String = tspans.iter().map(|t| t.content.as_str()).collect();
            let segs = build_segments_from_text(&tspans, &content, true);
            let l = layout_with_paragraphs(&content, c["width"].as_f64().unwrap(), 10.0, &segs,
                                           &|s: &str| 10.0 * s.chars().count() as f64);
            let letters: Vec<char> = content.chars().collect();
            let mut got = serde_json::json!({
                "lines": l.lines.iter().map(|x| [x.start, x.end]).collect::<Vec<_>>(),
            });
            let hyphens: Vec<usize> = (0..l.lines.len()).filter(|&i| l.lines[i].trailing_hyphen).collect();
            if !hyphens.is_empty() { got["hyphens"] = serde_json::json!(hyphens); }
            if c.get("rights").is_some() {
                got["rights"] = l.lines.iter().map(|x| l.glyphs[x.glyph_start..x.glyph_end].iter()
                    .filter(|g| letters.get(g.idx).is_some_and(|c| !c.is_whitespace()))
                    .next_back().map_or(0.0, |g| (g.right * 1e6).round() / 1e6)).collect();
            }
            let want: serde_json::Map<_, _> = ["lines", "hyphens", "rights"].into_iter()
                .filter_map(|k| Some((k.to_string(), c.get(k)?.clone()))).collect();
            if got != serde_json::Value::Object(want.clone()) {
                wrong.push(format!("{}\n   got  {got}\n   want {}", c["name"], serde_json::Value::Object(want)));
            }
        }
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
    }
}
