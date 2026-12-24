//! Layout for text that flows along a path.
//!
//! For each character in the content this computes its position and tangent
//! along an arc-length parameterised path. Returned data supports both
//! rendering and hit-testing (mouse → cursor index).

use crate::algorithms::text_layout::{cluster_end_indices, letter_widths, shaped_spacing_after_runs};
use crate::geometry::element::{flatten_path_commands, PathCommand, TextPathElem};
use crate::geometry::measure::arc_lengths;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathGlyph {
    pub idx: usize,
    /// Arc-length offset of the glyph's left edge along the path.
    pub offset: f64,
    /// Width of the glyph in pixels, and the spacing after it.
    pub width: f64,
    pub after: f64,
    /// Center point (x, y) of the glyph baseline.
    pub cx: f64,
    pub cy: f64,
    /// Tangent angle (radians) of the path at the glyph center.
    pub angle: f64,
    /// True if the glyph fell off the end of the path.
    pub overflow: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PathTextLayout {
    pub glyphs: Vec<PathGlyph>,
    /// Total arc length of the path.
    pub total_length: f64,
    pub font_size: f64,
    pub char_count: usize,
    /// Row 112: the (x, y, tangent angle) at `start_offset`, so an EMPTY layout
    /// still has a caret position (`cursor_pos(0)`); `None` on a degenerate path.
    pub start: Option<(f64, f64, f64)>,
    /// Exclusive char end index of each extended grapheme cluster (UAX #29).
    pub cluster_ends: Vec<usize>,
}

/// Compute glyph positions for `content` flowing along `d`.
///
/// `start_offset` is in [0, 1] (fraction of total path length).
/// `measure` says how wide a string is set ([`letter_widths`]).
pub fn layout_path_text(
    d: &[PathCommand],
    content: &str,
    start_offset: f64,
    font_size: f64,
    measure: &dyn Fn(&str) -> f64,
) -> PathTextLayout {
    layout_spaced_path_text(d, content, start_offset, font_size, 0.0, measure)
}

/// [`layout_path_text`] with `spacing` after each letter. `start_offset` is
/// unclamped: an anchored line may begin before the path.
pub fn layout_spaced_path_text(
    d: &[PathCommand],
    content: &str,
    start_offset: f64,
    font_size: f64,
    spacing: f64,
    measure: &dyn Fn(&str) -> f64,
) -> PathTextLayout {
    let after = shaped_spacing_after_runs(&[(content, measure)], spacing);
    let letters: Vec<_> = letter_widths(content, measure).into_iter().zip(after).collect();
    layout_at(d, content, font_size, &letters, |total| start_offset * total)
}

/// Lay out `tp`'s letters from the exact starting arc length the painter uses
/// (`tp.start_arc(total, advance)`), carrying `content`'s grapheme boundaries.
/// `letters`: each one's own width and the spacing after it, as they are drawn
/// (`text_runs::path_letter_widths`).
pub fn layout_path_element(
    tp: &TextPathElem,
    content: &str,
    letters: &[(f64, f64)],
) -> PathTextLayout {
    let advance: f64 = letters.iter().map(|(width, after)| width + after).sum();
    layout_at(&tp.d, content, tp.font_size, letters, |total| tp.start_arc(total, advance))
}

fn layout_at(
    d: &[PathCommand],
    content: &str,
    font_size: f64,
    letters: &[(f64, f64)],
    start_arc_for_total: impl FnOnce(f64) -> f64,
) -> PathTextLayout {
    let pts = flatten_path_commands(d);
    let lengths = arc_lengths(&pts);
    let total = lengths.last().copied().unwrap_or(0.0);

    let mut glyphs = Vec::new();
    let n = letters.len();
    let cluster_ends = if content.is_empty() { Vec::new() } else { cluster_end_indices(content) };

    if total <= 0.0 || pts.is_empty() {
        return PathTextLayout { glyphs, total_length: total, font_size, char_count: n, start: None, cluster_ends };
    }

    let start_arc = start_arc_for_total(total);
    let start = Some(sample_at_arc(&pts, &lengths, start_arc));
    let mut cur_arc = start_arc;

    for (i, &(width, after)) in letters.iter().enumerate() {
        // The letter's own middle, as it is painted: the spacing after it is
        // no part of it (SVG 2, text on a path; TYPE_TOOL.md).
        let center_arc = cur_arc + width / 2.0;
        let overflow = center_arc < 0.0 || center_arc > total;
        let (cx, cy, angle) = sample_at_arc(&pts, &lengths, center_arc.min(total));
        glyphs.push(PathGlyph {
            idx: i,
            offset: cur_arc,
            width,
            after,
            cx,
            cy,
            angle,
            overflow,
        });
        cur_arc += width + after;
    }

    PathTextLayout { glyphs, total_length: total, font_size, char_count: n, start, cluster_ends }
}

/// Sample (x, y, tangent_angle) at a given arc length.
fn sample_at_arc(
    pts: &[(f64, f64)],
    lengths: &[f64],
    arc: f64,
) -> (f64, f64, f64) {
    if pts.len() < 2 {
        let p = pts.first().copied().unwrap_or((0.0, 0.0));
        return (p.0, p.1, 0.0);
    }
    let arc = arc.max(0.0);
    for i in 1..lengths.len() {
        if lengths[i] >= arc {
            let seg = lengths[i] - lengths[i - 1];
            let t = if seg > 0.0 {
                (arc - lengths[i - 1]) / seg
            } else {
                0.0
            };
            let (ax, ay) = pts[i - 1];
            let (bx, by) = pts[i];
            let x = ax + t * (bx - ax);
            let y = ay + t * (by - ay);
            let angle = (by - ay).atan2(bx - ax);
            return (x, y, angle);
        }
    }
    let last = pts.len() - 1;
    let (ax, ay) = pts[last - 1];
    let (bx, by) = pts[last];
    (bx, by, (by - ay).atan2(bx - ax))
}

impl PathTextLayout {
    /// Cursor visual position at index `cursor` (0..=char_count).
    /// Returns (x, y, angle) of the cursor base.
    pub fn cursor_pos(&self, cursor: usize) -> Option<(f64, f64, f64)> {
        // Row 112: with no glyphs the caret sits at the start point, along the
        // path's tangent there (the session's first character goes there).
        if self.glyphs.is_empty() {
            return self.start;
        }
        if cursor == 0 {
            let g = &self.glyphs[0];
            // Move from center back to left edge.
            let (dx, dy) = (-g.angle.cos() * g.width / 2.0, -g.angle.sin() * g.width / 2.0);
            return Some((g.cx + dx, g.cy + dy, g.angle));
        }
        if cursor >= self.glyphs.len() {
            let g = self.glyphs.last().unwrap();
            let right = g.width / 2.0 + g.after;
            let (dx, dy) = (g.angle.cos() * right, g.angle.sin() * right);
            return Some((g.cx + dx, g.cy + dy, g.angle));
        }
        let g = &self.glyphs[cursor];
        let (dx, dy) = (-g.angle.cos() * g.width / 2.0, -g.angle.sin() * g.width / 2.0);
        Some((g.cx + dx, g.cy + dy, g.angle))
    }

    /// Hit-test a point against this path-text layout. Returns the cluster-boundary
    /// cursor index that minimizes the distance to the click.
    pub fn hit_test(&self, x: f64, y: f64) -> usize {
        if self.glyphs.is_empty() {
            return 0;
        }
        let n = self.glyphs.len();
        let mut best_idx = 0usize;
        let mut best_dist = f64::INFINITY;
        let mut consider = |cs: usize, ce: usize| {
            if cs >= n || ce <= cs {
                return;
            }
            let hi = ce.min(n);
            // Not drawn, so not clicked.
            if self.glyphs[cs..hi].iter().all(|g| g.overflow) {
                return;
            }
            let g_first = &self.glyphs[cs];
            let g_last = &self.glyphs[hi - 1];
            let half_b = g_first.width / 2.0;
            let bx = g_first.cx - g_first.angle.cos() * half_b;
            let by = g_first.cy - g_first.angle.sin() * half_b;
            let half_a = g_last.width / 2.0 + g_last.after;
            let ax = g_last.cx + g_last.angle.cos() * half_a;
            let ay = g_last.cy + g_last.angle.sin() * half_a;
            let db = ((x - bx).powi(2) + (y - by).powi(2)).sqrt();
            let da = ((x - ax).powi(2) + (y - ay).powi(2)).sqrt();
            if db < best_dist {
                best_dist = db;
                best_idx = cs;
            }
            if da < best_dist {
                best_dist = da;
                best_idx = ce;
            }
        };
        if self.cluster_ends.is_empty() {
            for i in 0..n {
                consider(i, i + 1);
            }
        } else {
            let mut cs = 0usize;
            for &ce in &self.cluster_ends {
                consider(cs, ce);
                cs = ce;
            }
        }
        best_idx
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn straight() -> Vec<PathCommand> {
        vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::LineTo { x: 100.0, y: 0.0 },
        ]
    }

    fn fixed(w: f64) -> Box<dyn Fn(&str) -> f64> {
        Box::new(move |s: &str| s.chars().count() as f64 * w)
    }

    #[test]
    fn empty_content_is_empty_layout() {
        let m = fixed(10.0);
        let l = layout_path_text(&straight(), "", 0.0, 16.0, m.as_ref());
        assert_eq!(l.char_count, 0);
        assert!(l.glyphs.is_empty());
    }

    #[test]
    fn glyphs_advance_along_straight_path() {
        let m = fixed(10.0);
        let l = layout_path_text(&straight(), "abc", 0.0, 16.0, m.as_ref());
        assert_eq!(l.glyphs.len(), 3);
        // Centers at 5, 15, 25.
        assert!((l.glyphs[0].cx - 5.0).abs() < 1e-6);
        assert!((l.glyphs[1].cx - 15.0).abs() < 1e-6);
        assert!((l.glyphs[2].cx - 25.0).abs() < 1e-6);
        // All on y=0 with angle 0.
        for g in &l.glyphs {
            assert!(g.cy.abs() < 1e-6);
            assert!(g.angle.abs() < 1e-6);
        }
    }

    #[test]
    fn cursor_pos_at_start_is_path_origin() {
        let m = fixed(10.0);
        let l = layout_path_text(&straight(), "abc", 0.0, 16.0, m.as_ref());
        let (x, y, _) = l.cursor_pos(0).unwrap();
        assert!(x.abs() < 1e-6);
        assert!(y.abs() < 1e-6);
    }

    /// Row 112 (flask §895): an EMPTY session draws its caret at the path point
    /// of `start_offset`, along the tangent, before the first character.
    #[test]
    fn cursor_pos_on_an_empty_layout_is_the_start_point_along_the_tangent() {
        let m = fixed(10.0);
        let l = layout_path_text(&straight(), "", 0.25, 16.0, m.as_ref());
        let (x, y, a) = l.cursor_pos(0).expect("an empty session still has a caret");
        assert!((x - 25.0).abs() < 1e-6 && y.abs() < 1e-6 && a.abs() < 1e-6, "({x}, {y}, {a})");
        let vertical = vec![
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::LineTo { x: 0.0, y: 100.0 },
        ];
        let l = layout_path_text(&vertical, "", 0.5, 16.0, m.as_ref());
        let (x, y, a) = l.cursor_pos(0).expect("a caret on the vertical path");
        assert!(x.abs() < 1e-6 && (y - 50.0).abs() < 1e-6 && (a - std::f64::consts::FRAC_PI_2).abs() < 1e-6, "({x}, {y}, {a})");
    }

    #[test]
    fn cursor_pos_at_end_is_after_last_glyph() {
        let m = fixed(10.0);
        let l = layout_path_text(&straight(), "abc", 0.0, 16.0, m.as_ref());
        let (x, _, _) = l.cursor_pos(3).unwrap();
        assert!((x - 30.0).abs() < 1e-6);
    }

    #[test]
    fn hit_test_picks_nearest_cursor_index() {
        let m = fixed(10.0);
        let l = layout_path_text(&straight(), "abc", 0.0, 16.0, m.as_ref());
        // Click at x=12 → between 'a' and 'b' → cursor 1.
        assert_eq!(l.hit_test(12.0, 0.0), 1);
        // Click well past end.
        assert_eq!(l.hit_test(1000.0, 0.0), 3);
        // Click at far left.
        assert_eq!(l.hit_test(-100.0, 0.0), 0);
    }

    #[test]
    fn start_offset_shifts_glyphs_along_path() {
        let m = fixed(10.0);
        let l = layout_path_text(&straight(), "abc", 0.5, 16.0, m.as_ref());
        // 50% of 100px = 50, then centers at 55, 65, 75.
        assert!((l.glyphs[0].cx - 55.0).abs() < 1e-6);
        assert!((l.glyphs[1].cx - 65.0).abs() < 1e-6);
        assert!((l.glyphs[2].cx - 75.0).abs() < 1e-6);
    }

    #[test]
    fn total_length_matches_straight_path() {
        let m = fixed(10.0);
        let l = layout_path_text(&straight(), "ab", 0.0, 16.0, m.as_ref());
        assert!((l.total_length - 100.0).abs() < 1e-6);
    }

    #[test]
    fn cursor_pos_for_index_in_middle() {
        let m = fixed(10.0);
        let l = layout_path_text(&straight(), "abc", 0.0, 16.0, m.as_ref());
        let (x, _, _) = l.cursor_pos(1).unwrap();
        // Between 'a' and 'b' → arc-length 10.
        assert!((x - 10.0).abs() < 1e-6);
    }

    #[test]
    fn empty_path_has_zero_total_length() {
        let m = fixed(10.0);
        let l = layout_path_text(&[], "abc", 0.0, 16.0, m.as_ref());
        assert_eq!(l.total_length, 0.0);
    }

    #[test]
    fn glyphs_overflow_when_path_too_short() {
        let m = fixed(10.0);
        // 100px path, 12 chars at 10px each = 120 → some overflow.
        let l = layout_path_text(&straight(), "abcdefghijkl", 0.0, 16.0, m.as_ref());
        assert!(l.glyphs.iter().any(|g| g.overflow));
    }

    /// Row 770: an anchored line may begin before its path. Letters off either
    /// end are not drawn, so a click never lands on one. The same numbers stand
    /// in the reference's and JasSwift's test of this name.
    #[test]
    fn letters_off_the_path_are_hidden_and_take_no_click() {
        let m = fixed(10.0);
        let at = |text: &str, start: f64| layout_path_text(&straight(), text, start, 16.0, m.as_ref());
        let before = at("abcd", -0.2);
        assert_eq!(before.glyphs.iter().map(|g| g.overflow).collect::<Vec<_>>(), [true, true, false, false]);
        assert!((before.glyphs[2].cx - 5.0).abs() < 1e-6 && (before.glyphs[3].cx - 15.0).abs() < 1e-6);
        assert_eq!([-50.0, 1.0, 9.0, 50.0].map(|x| before.hit_test(x, 0.0)), [2, 2, 3, 4]);
        // Twelve letters on a path of ten.
        assert_eq!([94.0, 96.0, 1000.0].map(|x| at("abcdefghijkl", 0.0).hit_test(x, 0.0)), [9, 10, 10]);
        // None is shown.
        assert_eq!([-50.0, 50.0].map(|x| at("abcd", -1.0).hit_test(x, 0.0)), [0, 0]);
        // The letter is on the path and the accent it wears is past the end.
        let accent = at("e\u{301}a", 0.88);
        assert_eq!(accent.glyphs.iter().map(|g| g.overflow).collect::<Vec<_>>(), [false, true, true]);
        assert_eq!([80.0, 120.0].map(|x| accent.hit_test(x, 0.0)), [0, 2]);
        // Row 788: the caret after the last letter stands past its spacing, and
        // a click goes by the half of the letter and its spacing, as on a line.
        let spaced = layout_spaced_path_text(&straight(), "ab", 0.1, 16.0, 6.0, m.as_ref());
        assert_eq!([0, 1, 2].map(|i| spaced.cursor_pos(i).unwrap().0.round()), [10.0, 26.0, 42.0]);
        assert_eq!([14.0, 17.0, 19.0, 25.0, 33.0, 35.0, 41.0].map(|x| spaced.hit_test(x, 0.0)), [0, 0, 1, 1, 1, 2, 2]);
        // An empty line's caret stands where the path begins.
        assert_eq!(at("", -0.5).cursor_pos(0), Some((0.0, 0.0, 0.0)));
    }

    #[test]
    fn path_hit_test_never_lands_inside_grapheme_cluster() {
        // Row 708: pressing along type-on-a-path never puts the caret inside a cluster,
        // with or without letter-spacing.
        use unicode_segmentation::UnicodeSegmentation;
        let cluster_measure = |s: &str| -> f64 { s.graphemes(true).count() as f64 * 12.0 };
        for text in ["e\u{0301}a", "👨\u{200d}👩\u{200d}👧a", "क्षिa"] {
            let mut bounds = vec![0usize];
            let mut acc = 0usize;
            for g in text.graphemes(true) {
                acc += g.chars().count();
                bounds.push(acc);
            }
            let first_end = bounds[1];
            for spacing in [0.0, 6.0] {
                let lay = layout_spaced_path_text(&straight(), text, 0.0, 16.0, spacing, &cluster_measure);
                let mut x = -2.0;
                while x <= 40.0 {
                    let idx = lay.hit_test(x, 0.0);
                    assert!(
                        bounds.contains(&idx),
                        "text={text:?} sp={spacing} x={x}: hit_test={idx}, valid={bounds:?}"
                    );
                    x += 0.5;
                }
                let first_w = 12.0 + spacing;
                assert_eq!(lay.hit_test(first_w * 0.25, 0.0), 0, "left half {text:?} sp={spacing}");
                assert_eq!(lay.hit_test(first_w * 0.75, 0.0), first_end, "right half {text:?} sp={spacing}");
            }
        }
    }
}
