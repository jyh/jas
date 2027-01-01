//! The runs a laid-out multi-tspan text draws, line by line: the shared
//! plan for non-flat text (STATUS-flask § 449 / § 452).
//!
//! A renderer lays the element's whole content out once, with each
//! character measured in its own tspan's font
//! ([`text_layout::layout_with_paragraphs_widths`]), and then draws each
//! line as RUNS: the line's characters cut at every tspan boundary, each run
//! at the x the layout gave its first character. That is how Swift's canvas
//! weaves per-tspan attributes into each line (`CanvasSubwindow.swift`, the
//! per-line attributed string), and it is what lets a styled run WRAP, which
//! drawing the tspans one after another on a single baseline cannot.
//!
//! The plan is font-agnostic on purpose: a run names the tspan it came from
//! (an index into the element's `tspans`), and the renderer resolves that
//! tspan's font, weight, style and decoration itself, with its own fallback
//! to the element's.

use crate::algorithms::text_layout::{letter_widths, letters, TextLayout};

/// One run: `text` drawn at `x` (relative to the element's origin, as the
/// layout's glyph x is) in tspan `tspan`'s attributes.
#[derive(Debug, Clone, PartialEq)]
pub struct TextRun {
    pub text: String,
    pub x: f64,
    pub tspan: usize,
    /// The content index of the run's first character.
    pub start: usize,
    /// The size the run draws at (its tspan's, or the element's after a
    /// baseline shift's scale).
    pub size: f64,
    /// The run's own baseline offset from its line's (y down): its tspan's
    /// baseline shift, in pt with + up, so `dy` is its negation; 0 without one.
    pub dy: f64,
    /// The run's glyph rotation in degrees (+ clockwise): its tspan's own
    /// `rotate`, else the element's; 0 without either. A rotated run is ONE character, drawn in a
    /// frame rotated about its baseline origin (TSPAN.md "Rotation").
    pub rotate: f64,
    /// Its range's share of the scales, as factors: the run is drawn scaled about its
    /// beginning on its baseline, and turned after that.
    pub h: f64,
    pub v: f64,
    /// What stands after each of its letters, its scale aside.
    pub spacing: f64,
}

/// One laid-out line: its baseline (relative to the element's origin) and
/// its runs, left to right. A line with no drawable characters (an empty
/// line, or one holding only its hard break) has no runs.
#[derive(Debug, Clone, PartialEq)]
pub struct RunLine {
    pub baseline_y: f64,
    pub runs: Vec<TextRun>,
}

/// Each tspan's `[start, end)` character range in the element's content, in
/// order: the cumulative character counts of `contents`.
pub fn tspan_ranges<'a>(contents: impl IntoIterator<Item = &'a str>) -> Vec<(usize, usize)> {
    let mut at = 0usize;
    contents
        .into_iter()
        .map(|c| {
            let n = c.chars().count();
            let r = (at, at + n);
            at += n;
            r
        })
        .collect()
}

/// The runs of every line of `layout`, over `content` (the text it laid out)
/// and the tspans' character `ranges`.
pub fn line_runs(layout: &TextLayout, content: &str, ranges: &[(usize, usize)]) -> Vec<RunLine> {
    let chars: Vec<char> = content.chars().collect();
    layout.lines.iter().map(|line| {
        let glyphs = &layout.glyphs[line.glyph_start.min(layout.glyphs.len())..line.glyph_end.min(layout.glyphs.len())];
        let mut runs = Vec::new();
        for (ti, &(a, b)) in ranges.iter().enumerate() {
            let (s, e) = (a.max(line.start), b.min(line.end).min(chars.len()));
            if s >= e {
                continue;
            }
            let text: String = chars[s..e].iter().filter(|c| **c != '\n').collect();
            if text.is_empty() {
                continue;
            }
            // The run starts at its first character's glyph; a character the
            // layout placed no glyph for (it should not happen) drops the run
            // rather than guess an x.
            if let Some(g) = glyphs.iter().find(|g| g.idx == s) {
                runs.push(TextRun { text, x: g.x, tspan: ti, start: s, size: 0.0, dy: 0.0, rotate: 0.0, h: 1.0, v: 1.0, spacing: 0.0 });
            }
        }
        RunLine { baseline_y: line.baseline_y, runs }
    }).collect()
}

/// A face a run (or the element) is measured and drawn in. Each renderer
/// spells it as its own font string (the walk without the size, legacy's
/// canvas with `{size}px`).
#[derive(Debug, Clone, PartialEq)]
pub struct RunFace<'a> {
    pub family: &'a str,
    pub size: f64,
    pub weight: &'a str,
    pub style: &'a str,
}

/// The element's own face, its attributes as written: the face the layout's
/// glue, the synthetic hyphen and the list markers are measured in.
pub fn element_face(e: &crate::geometry::element::TextElem) -> RunFace<'_> {
    RunFace { family: &e.font_family, size: e.font_size, weight: &e.font_weight, style: &e.font_style }
}

/// A tspan's face: its own family, size, weight and style over the
/// element's, whose style is read as italic (or oblique) or normal. The one
/// rule every multi-tspan path uses.
pub fn tspan_face<'a>(
    e: &'a crate::geometry::element::TextElem,
    t: &'a crate::geometry::tspan::Tspan,
) -> RunFace<'a> {
    over(element_face(e), t)
}

/// What `t` says of its face, over `base`.
fn over<'a>(base: RunFace<'a>, t: &'a crate::geometry::tspan::Tspan) -> RunFace<'a> {
    RunFace {
        family: t.font_family.as_deref().unwrap_or(base.family),
        size: t.font_size.unwrap_or(base.size),
        weight: t.font_weight.as_deref().unwrap_or(base.weight),
        style: t.font_style.as_deref().unwrap_or(if matches!(base.style, "italic" | "oblique") { "italic" } else { "normal" }),
    }
}

/// The lines a range at `size` wears, its element saying `element` of them: how far
/// below the baseline, how thick.
pub fn lines_worn(element: &str, t: &crate::geometry::tspan::Tspan, size: f64) -> Vec<(f64, f64)> {
    [(DecorationKind::Underline, 0.12), (DecorationKind::LineThrough, -0.3)].into_iter()
        .filter(|(kind, _)| wears(element, t, *kind))
        .map(|(_, below)| (below * size, (size * 0.07).max(1.0))).collect()
}

/// One letter of a type on a path, with every mark that is part of it.
#[derive(Debug, Clone, PartialEq)]
pub struct PathLetter<'a> {
    pub text: String,
    pub face: RunFace<'a>,
    /// Where the letter's middle stands on the path, and the path's direction
    /// there in radians. Its baseline is the path.
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    /// How far on the next one stands, the spacing aside: half of it on either side of
    /// the middle.
    pub width: f64,
    /// Its part of each line it wears: how far below the path, how thick. As long
    /// as the letter and the spacing after it.
    pub lines: Vec<(f64, f64)>,
    pub spacing: f64,
    /// Index into `TextPathElem::tspans` for the range's own fill, stroke and lines.
    pub tspan: usize,
}

/// Type on a path as every renderer draws it (TYPE_TOOL.md, Type on a path): each
/// range in its own face, in its case, spaced and underlined as the Character panel
/// says, every letter turned to the path. The letters whose middle is past either end
/// are not drawn. None where a face cannot be measured. What would move a letter off
/// the path (a baseline shift, a scale, a turn of its own) is not drawn.
pub fn along_path<'a>(
    e: &'a crate::geometry::element::TextPathElem,
    measurer: &dyn Fn(&RunFace) -> Option<Box<dyn Fn(&str) -> f64>>,
) -> Option<Vec<PathLetter<'a>>> {
    let walk = crate::geometry::measure::PathWalk::new(&e.d);
    let total = walk.total();
    let base = RunFace { family: &e.font_family, size: e.font_size, weight: &e.font_weight, style: &e.font_style };
    let spacing = path_spacing(e);
    let shown: Vec<String> = e.tspans.iter().map(|t| in_case(&e.text_transform, &e.font_variant, t)).collect();
    let mut parts: Vec<(usize, &crate::geometry::tspan::Tspan, &str, RunFace<'a>, Box<dyn Fn(&str) -> f64>)> = Vec::new();
    for (ti, (t, text)) in e.tspans.iter().zip(&shown).enumerate() {
        if t.content.is_empty() { continue; }
        let face = over(base.clone(), t);
        let measure = measurer(&face)?;
        parts.push((ti, t, text.as_str(), face, measure));
    }
    // What stands after each character, read over the whole text as the caret has it: a
    // mark that begins a range is still part of the letter before it, and virama-joined
    // clusters that a range's face shapes as one glyph take one spacing (Row 710).
    let run_refs: Vec<(&str, &crate::algorithms::text_layout::Measurer<'_>)> = parts
        .iter()
        .map(|(_, _, text, _, m)| (*text, m.as_ref() as &crate::algorithms::text_layout::Measurer<'_>))
        .collect();
    let mut after = crate::algorithms::text_layout::shaped_spacing_after_runs(&run_refs, 1.0).into_iter();
    let mut items: Vec<(usize, String, RunFace<'a>, f64, f64, Vec<(f64, f64)>)> = Vec::new();
    let mut total_advance = 0.0;
    for (ti, t, shown, face, measure) in &parts {
        let lines = lines_worn(&e.text_decoration, t, face.size);
        let widths = letter_widths(shown, measure.as_ref());
        for (begins, letter) in crate::algorithms::text_layout::shaped_letters(shown, measure.as_ref()) {
            let (text, width) = (letter.to_string(), widths[begins]);
            let ends: f64 = after.by_ref().take(letter.chars().count()).sum();
            let spacing = ends * run_spacing(t, face.size, spacing);
            total_advance += width + spacing;
            items.push((*ti, text, face.clone(), width, spacing, lines.clone()));
        }
    }
    let (mut out, mut at) = (vec![], e.start_arc(total, total_advance));
    for (ti, text, face, width, spacing, lines) in items {
        let middle = at + width / 2.0;
        // A path of no length has no letter, and one of no known length has none.
        if !(total > 0.0 && middle <= total) { return Some(out); }
        if middle >= 0.0 {
            let (x, y, angle) = walk.at(middle);
            out.push(PathLetter { text, face, x, y, angle, width, lines, spacing, tspan: ti });
        }
        at += width + spacing;
    }
    Some(out)
}

/// The tracking and the kerning of a type on a path in px.
pub fn path_spacing(e: &crate::geometry::element::TextPathElem) -> [f64; 2] {
    [&e.letter_spacing, &e.kerning]
        .map(|v| crate::geometry::tspan::parse_em_as_thousandths(v).unwrap_or(0.0) * e.font_size / 1000.0)
}

/// The words of `e` as they are drawn: one width of [`path_letter_widths`] for each character.
pub fn path_shown_content(e: &crate::geometry::element::TextPathElem) -> String {
    e.tspans.iter().map(|t| in_case(&e.text_transform, &e.font_variant, t)).collect()
}

/// How wide each letter of `e` is along its path, and the spacing after it, as
/// [`along_path`] draws them.
pub fn path_letter_widths(
    e: &crate::geometry::element::TextPathElem,
    measurer: &dyn Fn(&RunFace) -> Box<dyn Fn(&str) -> f64>,
) -> Vec<(f64, f64)> {
    let base = RunFace { family: &e.font_family, size: e.font_size, weight: &e.font_weight, style: &e.font_style };
    let spacing = path_spacing(e);
    let shown: Vec<String> = e.tspans.iter().map(|t| in_case(&e.text_transform, &e.font_variant, t)).collect();
    let parts: Vec<(&str, Box<dyn Fn(&str) -> f64>, f64)> = e.tspans.iter().zip(&shown).map(|(t, text)| {
        let face = over(base.clone(), t);
        (text.as_str(), measurer(&face), run_spacing(t, face.size, spacing))
    }).collect();
    let run_refs: Vec<(&str, &crate::algorithms::text_layout::Measurer<'_>)> = parts
        .iter()
        .map(|(text, m, _)| (*text, m.as_ref() as &crate::algorithms::text_layout::Measurer<'_>))
        .collect();
    let after = crate::algorithms::text_layout::shaped_spacing_after_runs(&run_refs, 1.0);
    parts.iter()
        .flat_map(|(text, m, spacing)| letter_widths(text, m.as_ref()).into_iter().map(move |w| (w, *spacing)))
        .zip(after).map(|((w, spacing), ends)| (w, ends * spacing)).collect()
}

/// An element baseline shift as `(size_scale, y_shift)`, the flat path's
/// and Swift's law (`canvas/render.rs`; `parseBaselineShift`): `super` at
/// 0.7 x size and 0.35 x size up, `sub` at 0.7 x size and 0.2 x size down,
/// `Npt` N up at full size, none `(1, 0)`. `None` for a value that does not
/// read, which the router keeps away from the plan rather than guess.
pub fn baseline_shift(e: &crate::geometry::element::TextElem) -> Option<(f64, f64)> {
    match e.baseline_shift.as_str() {
        "" => Some((1.0, 0.0)),
        "super" => Some((0.7, -e.font_size * 0.35)),
        "sub" => Some((0.7, e.font_size * 0.2)),
        other => crate::geometry::tspan::parse_pt(other).map(|pt| (1.0, -pt)),
    }
}

/// The element's glyph rotation in degrees (`rotate`, the Character panel on
/// the whole text): empty is 0. `None` when it does not read, which gives no
/// plan rather than a guess.
pub fn element_rotation(e: &crate::geometry::element::TextElem) -> Option<f64> {
    if e.rotate.is_empty() { Some(0.0) } else { e.rotate.trim().parse::<f64>().ok() }
}

/// The tracking and the kerning in px at `size`, one that does not read as none.
fn spacings_px(e: &crate::geometry::element::TextElem, size: f64) -> [f64; 2] {
    spacings(e).map(|n| n.unwrap_or(0.0) * size / 1000.0)
}

/// Tracking plus numeric kerning as one uniform advance in px at `size`, the
/// flat path's and Swift's law (`canvas/render.rs`'s `letterSpacing`;
/// `letterSpacingPx`): each is `Nem`, empty and a kerning word are 0. `None` when
/// either is set and does not read: the router keeps that away from the plan
/// rather than guess.
pub fn letter_spacing(e: &crate::geometry::element::TextElem, size: f64) -> Option<f64> {
    let [tracking, kerning] = spacings(e);
    Some((tracking? + kerning?) * size / 1000.0)
}

/// The tracking and the kerning, each in thousandths of an em.
fn spacings(e: &crate::geometry::element::TextElem) -> [Option<f64>; 2] {
    let tracking = if e.letter_spacing.is_empty() { Some(0.0) } else { crate::geometry::tspan::parse_em_as_thousandths(&e.letter_spacing) };
    [tracking, crate::geometry::tspan::parse_kerning(&e.kerning)]
}

/// The face a tspan's run is measured and drawn in under a baseline shift's
/// `scale`: [`tspan_face`], whose size falls back to the element's SCALED
/// size; a tspan's own size is not scaled (Swift: `t.fontSize ?? effectiveFs`), and one
/// with a script of its own goes by that alone.
pub fn run_face<'a>(
    e: &'a crate::geometry::element::TextElem,
    t: &'a crate::geometry::tspan::Tspan,
    scale: f64,
) -> RunFace<'a> {
    let size = match script(t) {
        Some((k, _)) => t.font_size.unwrap_or(e.font_size) * k,
        None => t.font_size.unwrap_or(e.font_size * scale),
    };
    RunFace { size, ..tspan_face(e, t) }
}

/// What a range's own `jas_script` makes of its size, and how far down it stands, in
/// parts of that size: as the same word does for a whole text ([`baseline_shift`]).
fn script(t: &crate::geometry::tspan::Tspan) -> Option<(f64, f64)> {
    match t.jas_script.as_deref()? {
        "super" => Some((0.7, -0.35)),
        "sub" => Some((0.7, 0.2)),
        "none" => Some((1.0, 0.0)),
        _ => None,
    }
}

/// How far below its line's baseline a range stands, `line_dy` being how far the text's
/// own shift moved the line: its script undoes that.
pub fn run_dy(e: &crate::geometry::element::TextElem, t: &crate::geometry::tspan::Tspan, line_dy: f64) -> f64 {
    script(t).map_or(0.0, |(_, down)| down * t.font_size.unwrap_or(e.font_size) - line_dy) - t.baseline_shift.unwrap_or(0.0)
}

/// A range's own scales as factors; 1 where it has none, or no number above 0.
pub fn own_scale(t: &crate::geometry::tspan::Tspan) -> (f64, f64) {
    let read = |v: Option<f64>| v.map(|v| if v.is_finite() && v > 0.0 { v / 100.0 } else { 1.0 });
    (read(t.horizontal_scale).unwrap_or(1.0), read(t.vertical_scale).unwrap_or(1.0))
}

/// A range's share of the scales: its own take the place of the text's, which the
/// whole drawing has.
fn run_scale(e: &crate::geometry::element::TextElem, t: &crate::geometry::tspan::Tspan) -> (f64, f64) {
    let ((h, v), (eh, ev)) = (own_scale(t), letter_scale(e));
    (if t.horizontal_scale.is_some() { h / eh } else { 1.0 }, if t.vertical_scale.is_some() { v / ev } else { 1.0 })
}

/// What stands after each letter of a range drawn at `size`: its own tracking and
/// kerning, each in the place of the text's, whose two are `text` in px.
pub fn run_spacing(t: &crate::geometry::tspan::Tspan, size: f64, text: [f64; 2]) -> f64 {
    let kerning = t.jas_kerning_mode.as_deref().map(|k| crate::geometry::tspan::parse_kerning(k).unwrap_or(0.0) * size / 1000.0);
    t.letter_spacing.map_or(text[0], |v| v * size) + kerning.unwrap_or(text[1])
}

/// The width of each character of `runs`, each run with its measurer, its horizontal
/// scale and its spacing. A letter in two runs has the spacing of the one it ends in.
fn widths_of(runs: &[(&str, &crate::algorithms::text_layout::Measurer<'_>, f64, f64)]) -> Vec<f64> {
    let mut widths: Vec<f64> = runs.iter().flat_map(|(text, m, _, _)| letter_widths(text, m)).collect();
    let own = || runs.iter().flat_map(|&(text, _, h, spacing)| text.chars().map(move |_| (h, spacing)));
    if runs.iter().any(|r| r.3 != 0.0) {
        let refs: Vec<_> = runs.iter().map(|&(text, m, _, _)| (text, m)).collect();
        let after = crate::algorithms::text_layout::shaped_spacing_after_runs(&refs, 1.0);
        for ((w, ends), (_, spacing)) in widths.iter_mut().zip(after).zip(own()) { *w += ends * spacing; }
    }
    for (w, (h, _)) in widths.iter_mut().zip(own()) { *w *= h; }
    widths
}

/// A list marker placed relative to the element's origin, drawn in the
/// element's face.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedMarker {
    pub text: String,
    pub x: f64,
    pub baseline_y: f64,
    /// The size it draws at: the element's, after a baseline shift's scale.
    pub size: f64,
}

/// Which line a decoration draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecorationKind {
    Underline,
    LineThrough,
}

/// One decoration line, relative to the element's origin: a horizontal
/// stroke from `x0` to `x1` at `y`, `thickness` wide, in the fill of whoever
/// declares `text-decoration` (the tspan's effective fill when the tspan
/// overrides `text_decoration`, else the element's fill).
/// Under a turned glyph the stroke is that one glyph's, turned by `rotate`
/// degrees about the glyph's baseline origin `(x0, origin_y)`, as its run is.
#[derive(Debug, Clone, PartialEq)]
pub struct Decoration {
    pub kind: DecorationKind,
    pub x0: f64,
    pub x1: f64,
    pub y: f64,
    pub thickness: f64,
    /// The glyph's angle in degrees (+ clockwise); 0 for an unturned stroke.
    pub rotate: f64,
    /// The baseline the stroke is offset from (its run's, after any shift):
    /// the pivot's y when `rotate` is not 0, and where the scale holds still.
    pub origin_y: f64,
    /// Its range's share of the scales. Where either is not 1 the line is drawn in a
    /// frame of `rotate` and then this scale about `(x0, origin_y)`, `(x1 - x0) / h` long.
    pub h: f64,
    pub v: f64,
    /// The fill paint for this decoration line (row 624: the declaring
    /// tspan's effective fill when `t.text_decoration.is_some()`, else `e.fill`).
    pub fill: Option<crate::geometry::element::Fill>,
    /// The stroke paint for this decoration line (row 754: the declaring
    /// tspan's effective stroke when `t.text_decoration.is_some()`, else `e.stroke`).
    pub stroke: Option<crate::geometry::element::Stroke>,
}

/// Whether tspan `t` draws `kind`: its own tokens when it overrides (an
/// empty override is "none"), else the element's.
fn decorated(e: &crate::geometry::element::TextElem, t: &crate::geometry::tspan::Tspan, kind: DecorationKind) -> bool {
    wears(&e.text_decoration, t, kind)
}

fn wears(element: &str, t: &crate::geometry::tspan::Tspan, kind: DecorationKind) -> bool {
    let token = match kind { DecorationKind::Underline => "underline", DecorationKind::LineThrough => "line-through" };
    match &t.text_decoration {
        Some(own) => own.iter().any(|w| w == token),
        None => element.split_whitespace().any(|w| w == token),
    }
}

/// The decoration lines of a laid-out text: per line and per kind, each run
/// of contiguous decorated characters from its first glyph's x to its last
/// glyph's right. A decoration is drawn in its glyph's frame (TSPAN.md
/// "Decoration beside a shift or a turn", the browsers' law): it moves with
/// its tspan's own baseline shift, whoever declares it, and a turned glyph's
/// piece is that glyph's alone, turned with it. A soft wrap's trailing space and the synthetic hyphen are
/// not decorated; a justified line's stretched glue is, because the glyphs
/// carry the stretch. A change of tspan size cuts a piece, and each piece is
/// placed at its own size. Legacy's offsets and thickness
/// (`canvas/render.rs`, `draw_text_decorations`): an underline at baseline +
/// 0.12 x size, a line-through at baseline - 0.3 x size, max(0.07 x size, 1)
/// wide.
fn decorations(
    e: &crate::geometry::element::TextElem,
    layout: &TextLayout,
    chars: &[char],
    ranges: &[(usize, usize)],
    scale: f64,
    line_dy: f64,
    shifts: &[f64],
    element_angle: f64,
    measurers: &[Option<Box<dyn Fn(&str) -> f64>>],
) -> Vec<Decoration> {
    let owner = |i: usize| ranges.iter().position(|&(a, b)| a <= i && i < b);
    // Which characters begin a shaped letter of their range, as they are drawn.
    let mut begins = vec![false; chars.len()];
    for (ti, &(a, b)) in ranges.iter().enumerate() {
        let text: String = chars[a..b].iter().collect();
        if let Some(Some(m)) = measurers.get(ti) {
            for (k, _) in crate::algorithms::text_layout::shaped_letters(&text, m.as_ref()) {
                begins[a + k] = true;
            }
        } else {
            for (k, _) in letters(&text) { begins[a + k] = true; }
        }
    }
    // A decoration line at `size`: its offset from the baseline and thickness.
    let place = |kind: DecorationKind, size: f64| match kind {
        DecorationKind::Underline => size * 0.12,
        DecorationKind::LineThrough => -size * 0.3,
    };
    let mut out = Vec::new();
    for (line, &shift) in layout.lines.iter().zip(shifts) {
        let glyphs = &layout.glyphs[line.glyph_start.min(layout.glyphs.len())..line.glyph_end.min(layout.glyphs.len())];
        for kind in [DecorationKind::Underline, DecorationKind::LineThrough] {
            // (x0, x1, size, run dy, angle, fill): one piece of contiguous
            // decorated characters of one size, shift, and decoration fill; a
            // change of any starts a new piece, and a turned letter is a piece
            // of its own, its marks with it.
            type Piece = (f64, f64, f64, f64, f64, (f64, f64), Option<crate::geometry::element::Fill>, Option<crate::geometry::element::Stroke>);
            let mut span: Option<Piece> = None;
            let close = |span: &mut Option<Piece>, out: &mut Vec<Decoration>| {
                if let Some((x0, x1, size, rdy, angle, (h, v), fill, stroke)) = span.take() {
                    let origin_y = line.baseline_y + rdy;
                    out.push(Decoration {
                        kind, x0: x0 + shift, x1: x1 + shift, y: origin_y + place(kind, size),
                        thickness: (size * 0.07).max(1.0), rotate: angle, origin_y, h, v, fill, stroke,
                    });
                }
            };
            for g in glyphs {
                let drawn = g.idx < line.end && g.idx < chars.len() && !g.is_trailing_space && chars[g.idx] != '\n';
                if !drawn { continue; }
                let t = owner(g.idx);
                let on = t.is_some_and(|t| decorated(e, &e.tspans[t], kind));
                if !on {
                    close(&mut span, &mut out);
                    continue;
                }
                let size = t.map_or(e.font_size * scale, |t| run_face(e, &e.tspans[t], scale).size);
                let rdy = t.map_or(0.0, |t| run_dy(e, &e.tspans[t], line_dy));
                let hv = t.map_or((1.0, 1.0), |t| run_scale(e, &e.tspans[t]));
                let angle = t.and_then(|t| e.tspans[t].rotate).unwrap_or(element_angle);
                let deco_fill = t.map_or_else(
                    || e.fill.clone(),
                    |t| {
                        let ts = &e.tspans[t];
                        if ts.text_decoration.is_some() {
                            ts.effective_fill(&e.fill)
                        } else {
                            e.fill.clone()
                        }
                    },
                );
                let deco_stroke = t.map_or(e.stroke, |t| {
                    let ts = &e.tspans[t];
                    if ts.text_decoration.is_some() {
                        ts.effective_stroke(&e.stroke)
                    } else {
                        e.stroke
                    }
                });
                match &mut span {
                    Some((_x0, x1, s, d, a, sc, f, st)) if *a == angle && *sc == hv && (angle == 0.0 || !begins[g.idx]) && *s == size && *d == rdy && *f == deco_fill && *st == deco_stroke => {
                        *x1 = x1.max(g.right);
                    }
                    _ => {
                        close(&mut span, &mut out);
                        span = Some((g.x, g.right, size, rdy, angle, hv, deco_fill, deco_stroke));
                    }
                }
            }
            close(&mut span, &mut out);
        }
    }
    out
}

/// Bidirectional index map between source characters (what `TextEditSession`
/// edits) and drawn characters (what `TextLayout` / `PathTextLayout` lays out)
/// under per-tspan `text_transform` / `font_variant` (Row 625, e.g. `"ß"` -> `"SS"`).
#[derive(Debug, Clone)]
pub struct CaseMap {
    /// Length `src_len + 1`: `src_to_drawn[i]` is the drawn-character index
    /// where source character `i` begins, and `src_to_drawn[src_len]` is the
    /// total drawn-character count.
    src_to_drawn: Vec<usize>,
}

impl CaseMap {
    pub fn for_text(e: &crate::geometry::element::TextElem) -> Self {
        Self::from_tspans(&e.tspans, &e.text_transform, &e.font_variant)
    }

    pub fn for_text_path(tp: &crate::geometry::element::TextPathElem) -> Self {
        Self::from_tspans(&tp.tspans, &tp.text_transform, &tp.font_variant)
    }

    fn from_tspans(
        tspans: &[crate::geometry::tspan::Tspan],
        transform: &str,
        variant: &str,
    ) -> Self {
        let mut src_to_drawn = Vec::new();
        let mut drawn = 0usize;
        for t in tspans {
            let tt = t.text_transform.as_deref().unwrap_or(transform);
            let fv = t.font_variant.as_deref().unwrap_or(variant);
            let upper = tt == "uppercase" || fv == "small-caps";
            let lower = !upper && tt == "lowercase";
            for ch in t.content.chars() {
                src_to_drawn.push(drawn);
                drawn += if upper {
                    ch.to_uppercase().count()
                } else if lower {
                    ch.to_lowercase().count()
                } else {
                    1
                };
            }
        }
        src_to_drawn.push(drawn);
        Self { src_to_drawn }
    }

    /// Map a source cursor boundary (`0..=src_len`) to its drawn cursor boundary.
    pub fn to_drawn(&self, src: usize) -> usize {
        self.src_to_drawn[src.min(self.src_to_drawn.len() - 1)]
    }

    /// Map a drawn cursor boundary (`0..=drawn_len`) back to the nearest source
    /// cursor boundary (`0..=src_len`). Exact boundaries round-trip; a hit
    /// inside a multi-character expansion (e.g. between the two `'S'`s of
    /// `"ß"` -> `"SS"`) snaps to the nearer source boundary.
    pub fn to_source(&self, drawn: usize) -> usize {
        let last = self.src_to_drawn.len() - 1;
        let idx = self.src_to_drawn.partition_point(|&d| d <= drawn);
        if idx == 0 {
            return 0;
        }
        let i = idx - 1;
        if i >= last {
            return last;
        }
        let lo = self.src_to_drawn[i];
        let hi = self.src_to_drawn[i + 1];
        if drawn - lo < hi - drawn { i } else { i + 1 }
    }
}

/// A tspan's text with its case transform applied: the tspan's own
/// `text_transform` / `font_variant` over the element's; uppercase and small
/// caps upper-case, lowercase lower-cases. Mirrors Swift's `applyTextTransform`
/// and the flat renderers (including length-changing transforms like `"ß"` -> `"SS"`).
fn cased(e: &crate::geometry::element::TextElem, t: &crate::geometry::tspan::Tspan) -> String {
    in_case(&e.text_transform, &e.font_variant, t)
}

fn in_case(transform: &str, variant: &str, t: &crate::geometry::tspan::Tspan) -> String {
    let tt = t.text_transform.as_deref().unwrap_or(transform);
    let fv = t.font_variant.as_deref().unwrap_or(variant);
    if tt == "uppercase" || fv == "small-caps" {
        t.content.to_uppercase()
    } else if tt == "lowercase" {
        t.content.to_lowercase()
    } else {
        t.content.clone()
    }
}

/// Paragraph segments aligned to the cased content of `e` (so length-changing
/// case transforms like `"ß"` -> `"SS"` keep paragraph boundaries exact).
pub fn build_cased_segments(
    e: &crate::geometry::element::TextElem,
    content: &str,
) -> Vec<crate::algorithms::text_layout::ParagraphSegment> {
    let shown: Vec<String> = e.tspans.iter().map(|t| cased(e, t)).collect();
    crate::algorithms::text_layout_paragraph::build_segments_from_shown(
        &e.tspans,
        &shown,
        content,
        e.is_area_text(),
    )
}

/// The distance from one baseline to the next, for an element drawn at `size`:
/// its `line_height` in pt, or Auto, the first paragraph wrapper's
/// `jas:auto-leading` percent of the size, else 120 percent (CHARACTER.md).
pub fn leading(e: &crate::geometry::element::TextElem, size: f64) -> f64 {
    if !e.line_height.is_empty() && let Some(pt) = crate::geometry::tspan::parse_pt(&e.line_height) {
        return pt;
    }
    size * e.tspans.iter()
        .find(|t| t.jas_role.as_deref() == Some("paragraph"))
        .and_then(|t| t.jas_auto_leading)
        .unwrap_or(120.0) / 100.0
}

/// Put every line of `layout` on its baseline: 0.8 of the element's own size
/// under the line's top, whatever the leading, moved by the baseline shift's
/// `dy` (TYPE_TOOL.md "Where the lines and the caret are"). The layout knows
/// one number, the leading, and sets the first line by that. Each line's and
/// glyph's `top` shifts with the letters so hit-testing and selection
/// highlights match the drawn glyphs.
pub fn settle(e: &crate::geometry::element::TextElem, layout: &mut TextLayout, dy: f64) {
    let scale = baseline_shift(e).map_or(1.0, |(s, _)| s);
    let top_shift = 0.8 * e.font_size * (1.0 - scale) + dy;
    let baseline = |top: f64| top + 0.8 * e.font_size + dy;
    for l in &mut layout.lines {
        l.baseline_y = baseline(l.top);
        l.top += top_shift;
    }
    for g in &mut layout.glyphs {
        g.baseline_y = baseline(g.top);
        g.top += top_shift;
    }
}

/// Whether a range of a text on one line is moved along it (`dx`) or has a
/// transform of its own. A text of several lines or in a frame keeps its lines,
/// and neither is drawn there (TYPE_TOOL.md).
pub fn is_nudged(e: &crate::geometry::element::TextElem) -> bool {
    !e.is_area_text()
        && !e.content().contains('\n')
        && e.tspans.iter().any(|s| s.dx.is_some() || s.transform.is_some())
}

/// One non-empty range of a single-line moved text (`dx` or a range's own
/// transform), placed as `draw_segmented_text` and `emit_segmented_text` draw
/// it. `transform` maps range-local coordinates (baseline at `y = 0`, `y` down)
/// into element-relative coordinates (origin at `(e.x, e.y)`).
#[derive(Debug, Clone, PartialEq)]
pub struct MovedRange {
    pub start: usize,
    pub end: usize,
    pub size: f64,
    pub transform: crate::geometry::element::Transform,
    /// Cumulative character edges in range-local x: `edges[0] == 0.0`,
    /// `edges[k + 1] - edges[k]` is character `start + k`'s advance.
    pub edges: Vec<f64>,
    /// Where each letter that has a part in this range begins and ends in the whole
    /// text: one that begins or ends in a neighbour range reaches outside `start..end`.
    pub letters: Vec<(usize, usize)>,
}

/// Each non-empty range of a nudged single-line point text, in the frame the
/// canvas draws it in (element-relative: add `(e.x, e.y)` for element space).
pub fn moved_ranges(
    e: &crate::geometry::element::TextElem,
    measurer: &dyn Fn(&RunFace) -> Box<dyn Fn(&str) -> f64>,
) -> Vec<MovedRange> {
    use crate::geometry::element::Transform;
    let mut parts = Vec::new();
    let mut at = 0usize;
    let mut whole = String::new();
    for t in &e.tspans {
        if t.content.is_empty() { continue; }
        let face = run_face(e, t, 1.0);
        let m = measurer(&face);
        let shown = cased(e, t);
        let ws = letter_widths(&shown, &*m);
        whole.push_str(&shown);
        let width: f64 = ws.iter().sum();
        let dx_px = t.dx.unwrap_or(0.0) * face.size;
        let end = at + ws.len();
        parts.push((t, at, end, face.size, dx_px, ws, width));
        at = end;
    }
    let total: f64 = parts.iter().map(|(t, _, _, _, dx_px, _, width)| dx_px + width * own_scale(t).0).sum();
    let ends = crate::algorithms::text_layout::cluster_end_indices(&whole);
    let all: Vec<(usize, usize)> = std::iter::once(0).chain(ends.iter().copied()).zip(ends.iter().copied()).collect();
    let mut pen_x = e.anchor_shift(total);
    let mut out = Vec::with_capacity(parts.len());
    for (t, start, end, size, dx_px, ws, width) in parts {
        pen_x += dx_px;
        let baseline_y = 0.8 * e.font_size + run_dy(e, t, 0.0);
        let (h, v) = own_scale(t);
        let turn = t.rotate.unwrap_or(0.0).to_radians();
        let (sin, cos) = turn.sin_cos();
        let transform = Transform::translate(pen_x, baseline_y)
            .multiply(&t.transform.unwrap_or(Transform::IDENTITY))
            .multiply(&Transform::scale(h, v))
            .multiply(&Transform { a: cos, b: sin, c: -sin, d: cos, e: 0.0, f: 0.0 });
        let mut edges = Vec::with_capacity(ws.len() + 1);
        edges.push(0.0);
        let mut acc = 0.0;
        for w in ws { acc += w; edges.push(acc); }
        let letters = all.iter().copied().filter(|&(from, to)| from < end && to > start).collect();
        out.push(MovedRange { start, end, size, transform, edges, letters });
        pen_x += width * h;
    }
    out
}

/// The caret segment `(top, bottom)` in `e`'s own frame for a nudged text.
pub fn moved_caret(
    e: &crate::geometry::element::TextElem,
    ranges: &[MovedRange],
    cursor: usize,
) -> ((f64, f64), (f64, f64)) {
    let Some(last) = ranges.last() else {
        return ((e.x, e.y), (e.x, e.y + e.font_size));
    };
    let (r, lx) = match ranges.iter().find(|r| r.start <= cursor && cursor < r.end) {
        Some(r) => (r, r.edges[cursor - r.start]),
        None => (last, *last.edges.last().unwrap_or(&0.0)),
    };
    let (tx, ty) = r.transform.apply_point(lx, -0.8 * r.size);
    let (bx, by) = r.transform.apply_point(lx, 0.2 * r.size);
    ((e.x + tx, e.y + ty), (e.x + bx, e.y + by))
}

/// Map a point `(x, y)` in `e`'s own frame to a cursor index for a nudged text.
pub fn moved_hit_test(
    e: &crate::geometry::element::TextElem,
    ranges: &[MovedRange],
    x: f64,
    y: f64,
) -> usize {
    if ranges.is_empty() { return 0; }
    let (px, py) = (x - e.x, y - e.y);
    let mut best_dist = f64::INFINITY;
    let mut best_idx = 0usize;
    for r in ranges {
        let (y0, y1) = (-0.8 * r.size, 0.2 * r.size);
        let inv = r.transform.inverse();
        for &(from, to) in &r.letters {
            let (x0, x1) = (r.edges[from.max(r.start) - r.start], r.edges[to.min(r.end) - r.start]);
            // A part that goes on with a letter of the range before is after it.
            let before = if from < r.start { to } else { from };
            let (lo_x, hi_x) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
            let (dist, idx) = if let Some(inv) = inv {
                let (lx, ly) = inv.apply_point(px, py);
                let (cx, cy) = (lx.clamp(lo_x, hi_x), ly.clamp(y0, y1));
                let (wx, wy) = r.transform.apply_point(cx, cy);
                let idx = if lx < (x0 + x1) * 0.5 { before } else { to };
                ((px - wx).hypot(py - wy), idx)
            } else {
                let (wx, wy) = r.transform.apply_point((x0 + x1) * 0.5, (y0 + y1) * 0.5);
                ((px - wx).hypot(py - wy), before)
            };
            if dist < best_dist || (dist == 0.0 && best_dist == 0.0) {
                best_dist = dist;
                best_idx = idx;
            }
        }
    }
    best_idx
}

/// The layout any text is drawn by, flat or styled, for what has to know where
/// a letter is without drawing it (the file's placed lines, the caret, a
/// press, the box): the flat path's (words measured whole) where every letter
/// is in the element's own face with no spacing, else the plan's (each letter
/// in its own face). A value that does not read is as if it were not there.
/// A point text's anchor is not in it: [`anchored`].
pub fn layout_as_drawn(
    e: &crate::geometry::element::TextElem,
    measurer: &dyn Fn(&RunFace) -> Box<dyn Fn(&str) -> f64>,
) -> TextLayout {
    layout_as_drawn_with_case(e, measurer, true)
}

/// Like [`layout_as_drawn`], but keeps each tspan's source characters uncased.
/// Used by `svg/lines.rs` when a case transform changes the character count
/// (e.g. `"ß"` -> `"SS"`), mirroring Swift `textAsDrawn(v, cased: false)`.
pub fn layout_as_drawn_uncased(
    e: &crate::geometry::element::TextElem,
    measurer: &dyn Fn(&RunFace) -> Box<dyn Fn(&str) -> f64>,
) -> TextLayout {
    layout_as_drawn_with_case(e, measurer, false)
}

fn layout_as_drawn_with_case(
    e: &crate::geometry::element::TextElem,
    measurer: &dyn Fn(&RunFace) -> Box<dyn Fn(&str) -> f64>,
    apply_case: bool,
) -> TextLayout {
    let (scale, dy) = baseline_shift(e).unwrap_or((1.0, 0.0));
    let base = RunFace { size: e.font_size * scale, ..element_face(e) };
    let text_spacing = spacings_px(e, base.size);
    let measure = measurer(&base);
    let shown: Vec<String> = e.tspans.iter().map(|t| if apply_case { cased(e, t) } else { t.content.clone() }).collect();
    let content = shown.concat();
    let widths: Option<Vec<f64>> = (!e.render_is_flat() || text_spacing != [0.0; 2]).then(|| {
        let parts: Vec<(&str, Box<dyn Fn(&str) -> f64>, f64, f64)> = e.tspans.iter().zip(&shown)
            .filter(|(_, text)| !text.is_empty())
            .map(|(t, text)| {
                let face = run_face(e, t, scale);
                (text.as_str(), measurer(&face), run_scale(e, t).0, run_spacing(t, face.size, text_spacing))
            })
            .collect();
        widths_of(&parts.iter().map(|(text, m, h, spacing)| (*text, m.as_ref() as _, *h, *spacing)).collect::<Vec<_>>())
    });
    let segments = crate::algorithms::text_layout_paragraph::build_segments_from_shown(&e.tspans, &shown, &content, e.is_area_text());
    let mut layout = crate::algorithms::text_layout::layout_with_paragraphs_widths(
        &content, if e.is_area_text() { e.width } else { 0.0 }, leading(e, base.size), &segments, &*measure, widths.as_deref());
    settle(e, &mut layout, dy);
    if is_nudged(e) && let Some(line) = layout.lines.first_mut() {
        let mut cum_dx = 0.0;
        let mut at = 0usize;
        for (t, text) in e.tspans.iter().zip(&shown) {
            if text.is_empty() { continue; }
            let n = text.chars().count();
            cum_dx += t.dx.unwrap_or(0.0) * run_face(e, t, 1.0).size;
            if cum_dx != 0.0 {
                for g in &mut layout.glyphs[line.glyph_start..line.glyph_end] {
                    if g.idx >= at && g.idx < at + n {
                        g.x += cum_dx;
                        g.right += cum_dx;
                    }
                }
            }
            at += n;
        }
        if let Some(last) = layout.glyphs[line.glyph_start..line.glyph_end].last() {
            line.width = last.right;
        }
    }
    layout
}

/// The horizontal and vertical scale the canvas draws a text's letters with,
/// about the text's own corner; 1 where there is none or it does not read
/// (or is non-positive / non-finite).
pub fn letter_scale(e: &crate::geometry::element::TextElem) -> (f64, f64) {
    let read = |s: &str| {
        if s.is_empty() {
            1.0
        } else {
            s.trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v > 0.0)
                .map_or(1.0, |v| v / 100.0)
        }
    };
    (read(&e.horizontal_scale), read(&e.vertical_scale))
}

/// A point text's box in points from its own corner, where something moves its
/// letters from where a plain line of them would be: `(left, top, width, height)`.
/// `None` where nothing does, and the widest line measured whole is the box.
pub fn moved_letters_box(
    e: &crate::geometry::element::TextElem,
    measurer: &dyn Fn(&RunFace) -> Box<dyn Fn(&str) -> f64>,
) -> Option<(f64, f64, f64, f64)> {
    if is_nudged(e) {
        let ranges = moved_ranges(e, measurer);
        if ranges.is_empty() {
            return Some((0.0, 0.0, 0.0, e.font_size));
        }
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for r in &ranges {
            let w = *r.edges.last().unwrap_or(&0.0);
            for (lx, ly) in [(0.0, -0.8 * r.size), (w, -0.8 * r.size), (0.0, 0.2 * r.size), (w, 0.2 * r.size)] {
                let (px, py) = r.transform.apply_point(lx, ly);
                min_x = min_x.min(px);
                min_y = min_y.min(py);
                max_x = max_x.max(px);
                max_y = max_y.max(py);
            }
        }
        return Some((min_x, min_y, max_x - min_x, max_y - min_y));
    }
    let plain = [
        &e.letter_spacing,
        &e.kerning,
        &e.horizontal_scale,
        &e.vertical_scale,
        &e.baseline_shift,
        &e.text_transform,
        &e.font_variant,
    ]
    .iter()
    .all(|s| s.is_empty());
    let has_para = e.tspans.iter().any(|t| t.jas_role.as_deref() == Some("paragraph"));
    if plain && e.render_is_flat() && !has_para {
        return None;
    }
    let layout = anchored(e, layout_as_drawn(e, measurer));
    let ends = |i: usize| {
        let l = &layout.lines[i];
        let from = layout.line_x(i);
        (from, layout.glyphs[l.glyph_start..l.glyph_end].last().map_or(from, |g| g.right))
    };
    let (mut left, mut right) = (0..layout.lines.len()).map(ends).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), (x, y)| (a.min(x), b.max(y)));
    if has_para {
        let shown: Vec<String> = e.tspans.iter().map(|t| cased(e, t)).collect();
        let content = shown.concat();
        let segments = crate::algorithms::text_layout_paragraph::build_segments_from_shown(&e.tspans, &shown, &content, false);
        for m in crate::algorithms::text_layout_paragraph::list_marker_paragraphs(&layout, &segments) {
            left = left.min(m.indent);
            right = right.max(m.indent);
        }
    }
    let (scale, dy) = baseline_shift(e).unwrap_or((1.0, 0.0));
    let top_shift = 0.8 * e.font_size * (1.0 - scale) + dy;
    let (h, v) = letter_scale(e);
    Some((left * h, top_shift * v, (right - left) * h, point_text_height(e, layout.lines.len()) * v))
}

/// From a point text's `y` to 0.2 of its size under the last of its `lines`,
/// its vertical scale aside.
pub fn point_text_height(e: &crate::geometry::element::TextElem, lines: usize) -> f64 {
    let (scale, dy) = baseline_shift(e).unwrap_or((1.0, 0.0));
    if e.tspans.iter().any(|t| t.jas_role.as_deref() == Some("paragraph")) {
        // Paragraphs have space between them. No line of a point text wraps,
        // so how wide its letters are changes nothing here.
        let layout = layout_as_drawn(e, &|_| Box::new(|_| 0.0));
        return layout.lines.last().map_or(0.0, |l| l.baseline_y) - dy + 0.2 * e.font_size;
    }
    e.font_size + (lines - 1) as f64 * leading(e, e.font_size * scale)
}

/// `layout` with each line where the point text's anchor puts it: moved by the
/// anchor's share of the width its letters have.
pub fn anchored(e: &crate::geometry::element::TextElem, mut layout: TextLayout) -> TextLayout {
    let nudged = is_nudged(e);
    for line in &mut layout.lines {
        let glyphs = &mut layout.glyphs[line.glyph_start..line.glyph_end];
        let (Some(first), Some(last)) = (glyphs.first(), glyphs.last()) else { continue };
        let span = if nudged { last.right } else { last.right - first.x };
        let shift = e.anchor_shift(span);
        for g in glyphs { g.x += shift; g.right += shift; }
        line.width += shift;
    }
    layout
}

/// The whole plan a renderer draws: the runs of every line, then the
/// markers. Every x and baseline is relative to the element's origin.
#[derive(Debug, Clone, PartialEq)]
pub struct RunsPlan {
    pub lines: Vec<RunLine>,
    pub markers: Vec<PlacedMarker>,
    pub decorations: Vec<Decoration>,
}

/// Whether a laid-out line's glue was stretched (or shrunk) away from the
/// natural width of its whitespace: a justified line. Then a run drawn as one
/// string would put its later words at the natural space.
pub fn stretched(glyphs: &[crate::algorithms::text_layout::Glyph], line: &crate::algorithms::text_layout::LineInfo, chars: &[char], widths: &[f64]) -> bool {
    glyphs.iter().any(|g| {
        g.idx < line.end
            && !g.is_trailing_space
            && chars.get(g.idx).is_some_and(|c| c.is_whitespace())
            && widths.get(g.idx).is_some_and(|w| ((g.right - g.x) - w).abs() > 1e-6)
    })
}

/// A stretched line's runs, re-cut so each WORD is its own run at the x the
/// layout gave its first character, as the flat path draws a justified line
/// word by word. The whitespace between words is not drawn (it is invisible,
/// and the plan's router keeps decorations away from it).
fn word_runs(runs: &[TextRun], glyphs: &[crate::algorithms::text_layout::Glyph]) -> Vec<TextRun> {
    let mut out = Vec::new();
    for r in runs {
        let mut word = String::new();
        let mut word_start = 0usize;
        for (k, c) in r.text.chars().enumerate() {
            let at = r.start + k;
            if c.is_whitespace() {
                if !word.is_empty() {
                    push_word(&mut out, std::mem::take(&mut word), word_start, r.tspan, glyphs);
                }
            } else {
                if word.is_empty() { word_start = at; }
                word.push(c);
            }
        }
        if !word.is_empty() {
            push_word(&mut out, word, word_start, r.tspan, glyphs);
        }
    }
    out
}

/// `runs` with every run whose angle (`angle_of` its tspan: its own rotation,
/// else the element's) is not 0 cut into one run per letter (a mark is part of
/// its letter), each at its glyph's x (plus the line's anchor `shift`) and carrying the
/// angle; the synthetic hyphen has its glyph too. A letter the layout placed no glyph
/// for drops, as in [`line_runs`].
fn per_glyph(
    runs: Vec<TextRun>,
    angle_of: &dyn Fn(usize) -> f64,
    glyphs: &[crate::algorithms::text_layout::Glyph],
    shift: f64,
    measurers: &[Option<Box<dyn Fn(&str) -> f64>>],
) -> Vec<TextRun> {
    let mut out = Vec::new();
    for r in runs {
        let angle = angle_of(r.tspan);
        if angle == 0.0 {
            out.push(r);
        } else if let Some(Some(m)) = measurers.get(r.tspan) {
            for (k, letter) in crate::algorithms::text_layout::shaped_letters(&r.text, m.as_ref()) {
                if let Some(g) = glyphs.iter().find(|g| g.idx == r.start + k) {
                    out.push(TextRun { text: letter.to_string(), x: g.x + shift, start: r.start + k, rotate: angle, ..r.clone() });
                }
            }
        } else {
            for (k, letter) in letters(&r.text) {
                if let Some(g) = glyphs.iter().find(|g| g.idx == r.start + k) {
                    out.push(TextRun { text: letter.to_string(), x: g.x + shift, start: r.start + k, rotate: angle, ..r.clone() });
                }
            }
        }
    }
    out
}

fn push_word(out: &mut Vec<TextRun>, text: String, start: usize, tspan: usize, glyphs: &[crate::algorithms::text_layout::Glyph]) {
    if let Some(g) = glyphs.iter().find(|g| g.idx == start) {
        out.push(TextRun { text, x: g.x, tspan, start, size: 0.0, dy: 0.0, rotate: 0.0, h: 1.0, v: 1.0, spacing: 0.0 });
    }
}

/// The shared plan for non-flat text, which the legacy canvas
/// (`canvas/render.rs`) and the walk (`painter/element_render.rs`) both draw,
/// so the two cannot lay it out differently: each character measured in its
/// own tspan's face, the content laid out once
/// ([`text_layout::layout_with_paragraphs_widths`], the element's face for
/// glue and the synthetic hyphen), then each line as its [`line_runs`] and
/// the paragraphs' list markers. A justified (stretched) line is drawn word
/// by word, and a hyphenated break draws its hyphen.
///
/// `measurer` answers a face's measurer, or `None` when it cannot measure
/// that face; then there is no plan (the walk refuses rather than position
/// text by metrics belonging to no font).
///
/// Each line's baseline is [`leading`] and [`settle`]'s. What the plan does NOT
/// draw (a value that does not read; a tspan's dx or transform) is the router's
/// (`element_render::takes_the_runs`, `runs_plan_excludes`). A tspan's own size is drawn (its
/// characters measured and its run drawn at that size, on the element's
/// uniform leading), and so are a case transform (each tspan's text as
/// `cased` transforms it) and an element baseline shift ([`baseline_shift`]:
/// the element's size scaled, every baseline moved; each run and marker
/// carries the size it draws at), and tracking and kerning ([`letter_spacing`],
/// in every character's width so the layout matches the draw; the plan carries
/// the advance), and a point text's anchor (each line, with its decorations,
/// moved by `anchor_shift` of its own width; the markers stay at their indent),
/// a tspan's own baseline shift (its runs' `dy`), and a tspan's own rotation
/// (its runs cut per letter, each carrying `rotate`), and the element's
/// rotation the same way, a tspan's own overriding it. `None` also when the
/// element's rotation does not read. A scale is the renderer's frame.
/// `None` also when the shift or the spacing does not read.
pub fn plan(
    e: &crate::geometry::element::TextElem,
    measurer: &dyn Fn(&RunFace) -> Option<Box<dyn Fn(&str) -> f64>>,
) -> Option<RunsPlan> {
    let (scale, dy) = baseline_shift(e)?;
    let element_angle = element_rotation(e)?;
    let base = RunFace { size: e.font_size * scale, ..element_face(e) };
    letter_spacing(e, base.size)?;
    let text_spacing = spacings_px(e, base.size);
    let measure = measurer(&base)?;
    // Each tspan's characters as drawn: its case transform (its own over the
    // element's; small caps draws as uppercase), as Swift's per-run
    // `applyTextTransform` and the flat path (`to_uppercase` expands `"ß"` to
    // `"SS"`). Both `ranges` and `segments` count the cased `shown` strings.
    let shown: Vec<String> = e.tspans.iter().map(|t| cased(e, t)).collect();
    let content: String = shown.concat();
    let mut tspan_measurers: Vec<Option<Box<dyn Fn(&str) -> f64>>> = Vec::with_capacity(e.tspans.len());
    for (t, text) in e.tspans.iter().zip(&shown) {
        if text.is_empty() {
            tspan_measurers.push(None);
            continue;
        }
        let m = measurer(&run_face(e, t, scale))?;
        tspan_measurers.push(Some(m));
    }
    let own_spacing = |t: &crate::geometry::tspan::Tspan| run_spacing(t, run_face(e, t, scale).size, text_spacing);
    let runs: Vec<_> = e.tspans.iter().zip(&shown).zip(&tspan_measurers)
        .filter_map(|((t, text), m)| Some((text.as_str(), m.as_deref()? as _, run_scale(e, t).0, own_spacing(t))))
        .collect();
    let widths = widths_of(&runs);
    let max_w = if e.is_area_text() { e.width } else { 0.0 };
    let segments = crate::algorithms::text_layout_paragraph::build_segments_from_shown(
        &e.tspans, &shown, &content, e.is_area_text());
    let mut layout = crate::algorithms::text_layout::layout_with_paragraphs_widths(
        &content, max_w, leading(e, base.size), &segments, &*measure, Some(&widths));
    settle(e, &mut layout, dy);
    let ranges = tspan_ranges(shown.iter().map(|t| t.as_str()));
    let mut lines = line_runs(&layout, &content, &ranges);
    let chars: Vec<char> = content.chars().collect();
    // A point text's anchor moves each line by the width it draws: its
    // characters' widths (a line's range stops before its hard break, as
    // `LineInfo::end` says, so the break is not counted; `anchor_shift` is 0 for
    // area text and the default anchor). The markers stay at their indent.
    let shifts: Vec<f64> = layout.lines.iter().map(|line| {
        let w: f64 = (line.start..line.end.min(chars.len()))
            .map(|i| widths[i])
            .sum();
        e.anchor_shift(w)
    }).collect();
    for ((line, runs), shift) in layout.lines.iter().zip(lines.iter_mut()).zip(&shifts) {
        let glyphs = &layout.glyphs[line.glyph_start.min(layout.glyphs.len())..line.glyph_end.min(layout.glyphs.len())];
        if stretched(glyphs, line, &chars, &widths) {
            runs.runs = word_runs(&runs.runs, glyphs);
        }
        if line.trailing_hyphen {
            // The layout's hyphen glyph is the one past the line's last
            // character; it is drawn in that character's tspan.
            let hyphen = glyphs.iter().rev().find(|g| g.idx >= line.end && !g.is_trailing_space);
            let owner = ranges.iter().position(|&(a, b)| a < line.end && line.end <= b);
            if let (Some(g), Some(t)) = (hyphen, owner) {
                runs.runs.push(TextRun { text: "-".into(), x: g.x, tspan: t, start: line.end, size: 0.0, dy: 0.0, rotate: 0.0, h: 1.0, v: 1.0, spacing: 0.0 });
            }
        }
        // Each run at its resolved size, on the shifted baseline, offset by
        // its tspan's own shift (unscaled, as Swift's `baselineOffset`).
        for r in &mut runs.runs {
            let t = &e.tspans[r.tspan];
            r.size = run_face(e, t, scale).size;
            r.dy = run_dy(e, t, dy);
            (r.h, r.v) = run_scale(e, t);
            r.spacing = own_spacing(t);
            r.x += shift;
        }
        // A rotated tspan's runs, cut into one run per letter at the
        // layout's own glyph x: each glyph turns about its baseline origin
        // and the pen advances un-rotated (TSPAN.md "Rotation").
        let angle = |t: usize| e.tspans[t].rotate.unwrap_or(element_angle);
        if runs.runs.iter().any(|r| angle(r.tspan) != 0.0) {
            runs.runs = per_glyph(std::mem::take(&mut runs.runs), &angle, glyphs, *shift, &tspan_measurers);
        }
    }
    let markers = crate::algorithms::text_layout_paragraph::list_marker_paragraphs(&layout, &segments)
        .into_iter()
        .map(|m| PlacedMarker { baseline_y: layout.lines[m.line].baseline_y, text: m.text, x: m.indent, size: base.size })
        .collect();
    let decorations = decorations(e, &layout, &chars, &ranges, scale, dy, &shifts, element_angle, &tspan_measurers);
    Some(RunsPlan { lines, markers, decorations })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::algorithms::text_layout::{layout_with_paragraphs_widths, ParagraphSegment};

    fn fixed(w: f64) -> Box<dyn Fn(&str) -> f64> {
        Box::new(move |s: &str| s.chars().count() as f64 * w)
    }

    /// The caret along a path stands where the letters are drawn: in their case, with
    /// their spacing, in a face that sets them closer.
    #[test]
    fn the_widths_of_a_path_are_its_letters() {
        use crate::text_measure::kerning_measurer;
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 100"><text font-family="Arial" font-size="20" letter-spacing="0.1em" style="text-transform: uppercase;"><textPath path="M0,50 L400,50">av<tspan font-size="30">a v</tspan></textPath></text></svg>"#;
        let doc = crate::geometry::svg::svg_to_document(svg);
        let Some(crate::geometry::element::Element::TextPath(e)) = doc.get_element(&vec![0, 0]).cloned() else { panic!("a text on a path") };
        let drawn = along_path(&e, &|f| Some(kerning_measurer("", f.size))).unwrap();
        let widths = path_letter_widths(&e, &|f| kerning_measurer("", f.size));
        let edges: Vec<f64> = widths.iter().scan(0.0, |at, (w, after)| { let left = *at; *at += w + after; Some(left) }).collect();
        assert_eq!((drawn.len(), drawn[0].text.as_str()), (5, "A"));
        for (l, edge) in drawn.iter().zip(&edges) { assert!((l.x - l.width / 2.0 - edge).abs() < 1e-9, "{l:?} {edge}"); }
        assert_eq!(drawn.iter().map(|l| (l.width, l.spacing)).collect::<Vec<_>>(), widths);
        // 15 and 22.5 pt: A is 0.65 - 0.05 of the size, and 0.1 of the text's own after it,
        // which the reader gives the larger range in its own em, four decimals long.
        for (i, w) in [(0, 0.6 * 15.0), (4, 0.65 * 22.5)] { assert!((widths[i].0 - w).abs() < 1e-9 && (widths[i].1 - 1.5).abs() < 1e-3, "{widths:?}"); }
    }

    /// A mark that begins a range is still part of the letter before it: the letter is
    /// spaced once, where it is drawn as where the caret stands.
    #[test]
    fn a_mark_that_begins_a_range_of_a_path_is_spaced_with_its_letter() {
        let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 100\"><text font-family=\"Arial\" font-size=\"20\" letter-spacing=\"0.5em\"><textPath path=\"M0,50 L400,50\">e<tspan font-size=\"30\">\u{301}s</tspan>x</textPath></text></svg>";
        let doc = crate::geometry::svg::svg_to_document(svg);
        let Some(crate::geometry::element::Element::TextPath(e)) = doc.get_element(&vec![0, 0]).cloned() else { panic!("a text on a path") };
        let drawn = along_path(&e, &|f| Some(fixed(f.size))).unwrap();
        let widths = path_letter_widths(&e, &|f| fixed(f.size));
        let edges: Vec<f64> = widths.iter().scan(0.0, |at, (w, after)| { let left = *at; *at += w + after; Some(left) }).collect();
        for (l, want) in drawn.iter().zip([0.0, 7.5, 7.5, 7.5]) { assert!((l.spacing - want).abs() < 1e-3, "once after each letter: {l:?}"); }
        for (l, edge) in drawn.iter().zip(&edges) { assert!((l.x - l.width / 2.0 - edge).abs() < 1e-9, "{l:?} {edge}"); }
    }

    /// Row 826: a letter is turned as the path is at its own middle (TYPE_TOOL.md), as the
    /// caret beside it is and as Chrome turns it, not towards the place where it ends.
    #[test]
    fn a_letter_on_a_path_is_turned_as_the_path_is_at_its_middle() {
        use crate::algorithms::path_text_layout::layout_path_element;
        let on = |path: &str, start: i32| {
            let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200"><text font-family="Arial" font-size="20"><textPath path="{path}" startOffset="{start}">ABCD</textPath></text></svg>"#);
            let doc = crate::geometry::svg::svg_to_document(&svg);
            let Some(crate::geometry::element::Element::TextPath(e)) = doc.get_element(&vec![0, 0]).cloned() else { panic!("a text on a path") };
            e
        };
        let drawn = |e: &crate::geometry::element::TextPathElem| -> Vec<(f64, f64, f64)> {
            along_path(e, &|f| Some(fixed(f.size))).unwrap().iter().map(|l| (l.x, l.y, l.angle)).collect()
        };
        // Letters 15 pt wide; the corner stands at 24 pt, the end at 52.5, the last middle.
        // The second letter reaches over the corner, and the last over the end.
        let down = std::f64::consts::FRAC_PI_2;
        assert_eq!(drawn(&on("M0,0 H32 V38", 0)), [(7.5, 0.0, 0.0), (22.5, 0.0, 0.0), (24.0, 13.5, down), (24.0, 28.5, down)]);
        // Two pieces of 45 pt: a letter that reaches over the end of one does not lean
        // towards the other.
        let pieces = drawn(&on("M0,0 H60 M0,40 H60", 10));
        let want = [(15.0, 0.0), (30.0, 0.0), (45.0, 0.0), (15.0, 30.0)];
        assert_eq!(pieces.len(), 4);
        for ((x, y, angle), (wx, wy)) in pieces.iter().zip(want) { assert!((x - wx).abs() < 1e-9 && *y == wy && *angle == 0.0, "{pieces:?}"); }
        // A path of no length has no letter, not even one whose middle is where it begins.
        for (path, letters) in [("M5,5", 0), ("M5,5 M9,9", 0), ("M5,5 h1", 1)] {
            let mut e = on(path, 0);
            e.tspans[0].content = "A".into();
            e.text_anchor = "middle".into();
            assert_eq!(drawn(&e).len(), letters, "{path}");
        }
        let mut some = 0;
        for path in ["M0,0 H32 V38", "M0,0 H60 M0,40 H60 M9,9", "M20,200 A180,180 0 0 1 380,200", "M0,0 C0,40 40,40 40,0 S80,-40 80,0 Z"] {
            for start in (-90..=700).step_by(7) {
                let e = on(path, start);
                let widths = path_letter_widths(&e, &|f| fixed(f.size));
                let lay = layout_path_element(&e, &path_shown_content(&e), &widths);
                let lit: Vec<_> = lay.glyphs.iter().filter(|g| !g.overflow).map(|g| (g.cx, g.cy, g.angle)).collect();
                some += lit.len();
                assert_eq!(drawn(&e), lit, "{path} {start}");
            }
        }
        assert!(some > 300, "{some} letters");
    }

    /// Every letter as wide as `size`, however many characters it is made of; what is only
    /// a part of one stands on a circle of its own, as a face sets it.
    fn whole_letters(size: f64) -> Box<dyn Fn(&str) -> f64> {
        use unicode_segmentation::UnicodeSegmentation;
        Box::new(move |s| s.graphemes(true).count() as f64 * size)
    }

    /// A letter made of several characters (an accent, a conjunct, a family) is one sign:
    /// it is drawn whole on a path, once, spaced once, and underlined once.
    #[test]
    fn a_letter_of_several_characters_is_drawn_whole_on_a_path() {
        let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 100\"><text font-family=\"Arial\" font-size=\"20\" letter-spacing=\"0.5em\" text-decoration=\"underline\"><textPath path=\"M0,50 L400,50\">e\u{301}क्षि<tspan font-size=\"40\">👨\u{200d}👩\u{200d}👧x</tspan></textPath></text></svg>";
        let doc = crate::geometry::svg::svg_to_document(svg);
        let Some(crate::geometry::element::Element::TextPath(e)) = doc.get_element(&vec![0, 0]).cloned() else { panic!("a text on a path") };
        let drawn = along_path(&e, &|f| Some(whole_letters(f.size))).unwrap();
        // 15 and 30 pt, 7.5 after each.
        let got: Vec<_> = drawn.iter().map(|l| (l.text.as_str(), l.x, l.width, l.spacing, l.lines.len())).collect();
        assert_eq!(got, [("e\u{301}", 7.5, 15.0, 7.5, 1), ("क्षि", 30.0, 15.0, 7.5, 1),
                         ("👨\u{200d}👩\u{200d}👧", 60.0, 30.0, 7.5, 1), ("x", 97.5, 30.0, 7.5, 1)]);
    }

    /// Row 770: `text-anchor="middle"` and `"end"` on `<textPath>` shift the
    /// starting arc position left by half or all of the text's total advance
    /// (both by percent and by length), and letters whose centre falls before
    /// the path start are omitted.
    #[test]
    fn along_path_shifts_by_text_anchor_middle_and_end() {
        let parse_tp = |anchor: &str, off: &str, tracked: &str| {
            let ta = if anchor.is_empty() { String::new() } else { format!(r#" text-anchor="{anchor}""#) };
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 100"><text font-family="Arial" font-size="20"{ta}{tracked}><textPath path="M0,50 L400,50" startOffset="{off}">ABCD</textPath></text></svg>"#
            );
            let doc = crate::geometry::svg::svg_to_document(&svg);
            let Some(crate::geometry::element::Element::TextPath(e)) = doc.get_element(&vec![0, 0]).cloned() else {
                panic!("a text on a path");
            };
            e
        };
        // fixed(15.0): each char has width 15.0, total_advance = 60.0.
        // Tracking of 10 px, 7.5 pt, stands after every letter, the last one too, as in Chrome.
        let untracked = parse_tp("", "50%", "");
        let tracked = r#" letter-spacing="10""#;
        for (ls, adv, (anchor, k)) in [("", 60.0, ("middle", 0.5)), ("", 60.0, ("end", 1.0)), (tracked, 90.0, ("middle", 0.5)), (tracked, 90.0, ("end", 1.0))] {
            let tp_start = parse_tp("", "50%", ls);
            assert_eq!(tp_start.letter_spacing == untracked.letter_spacing, ls.is_empty());
            let start_pct = along_path(&tp_start, &|f| Some(fixed(f.size))).unwrap();
            for off in ["50%", "200"] {
                let tp = parse_tp(anchor, off, ls);
                let drawn = along_path(&tp, &|f| Some(fixed(f.size))).unwrap();
                assert_eq!(drawn.len(), start_pct.len(), "{anchor} {off}");
                for (a, s) in drawn.iter().zip(&start_pct) {
                    assert!(
                        ((s.x - a.x) - k * adv).abs() < 1e-9,
                        "{anchor} {off} {ls}: shifted {}, want {}",
                        s.x - a.x,
                        k * adv
                    );
                }
            }
        }
        // `end` at startOffset="0%" puts all letters before 0 -> empty; `middle` keeps the right half.
        let tp_end0 = parse_tp("end", "0%", "");
        let end_zero = along_path(&tp_end0, &|f| Some(fixed(f.size))).unwrap();
        assert!(end_zero.is_empty(), "end at 0% must draw nothing: {end_zero:?}");
        let tp_mid0 = parse_tp("middle", "0%", "");
        let mid_zero = along_path(&tp_mid0, &|f| Some(fixed(f.size))).unwrap();
        assert_eq!(mid_zero.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), vec!["C", "D"]);
    }

    /// The same where a letter is turned: it turns about its own origin as one, and so
    /// does its piece of a line.
    #[test]
    fn a_letter_of_several_characters_is_turned_whole() {
        let mut e = styled_area(0.0);
        e.height = 0.0;
        e.letter_spacing = "0.5em".into();
        e.text_decoration = "underline".into();
        e.tspans = vec![tspan("ab", None), tspan("e\u{301}क्षिx", Some("bold")), tspan("cd", None)];
        e.tspans[1].rotate = Some(30.0);
        let got = plan(&e, &|f| Some(whole_letters(f.size))).unwrap();
        let runs: Vec<_> = got.lines[0].runs.iter().map(|r| (r.text.as_str(), r.x, r.start, r.rotate)).collect();
        assert_eq!(runs, [("ab", 0.0, 0, 0.0), ("e\u{301}", 60.0, 2, 30.0), ("क्षि", 90.0, 4, 30.0), ("x", 120.0, 8, 30.0), ("cd", 150.0, 9, 0.0)]);
        let lines: Vec<_> = got.decorations.iter().map(|d| (d.x0, d.x1, d.rotate)).collect();
        assert_eq!(lines, [(0.0, 60.0, 0.0), (60.0, 90.0, 30.0), (90.0, 120.0, 30.0), (120.0, 150.0, 30.0), (150.0, 210.0, 0.0)]);
    }

    /// A word broken in a turned range has its hyphen where a flat one has it, turned.
    #[test]
    fn a_turned_words_hyphen_stands_where_a_flat_ones_does() {
        let seen = std::cell::RefCell::new(Vec::new());
        for align in [None, Some("justify".to_string())] {
            let mut e = styled_area(160.0);
            e.tspans = vec![e.tspans[0].clone(), tspan("go ", None), tspan("information", Some("bold"))];
            e.tspans[0].jas_hyphenate = Some(true);
            e.tspans[0].text_align = align;
            let hyphen = |e: &TextElem| {
                let p = plan(e, &faces(&seen)).unwrap();
                p.lines.iter().find_map(|l| l.runs.last().filter(|r| r.text == "-").map(|r| (r.x, r.start, r.rotate))).expect("a hyphen")
            };
            let (x, start, _) = hyphen(&e);
            e.tspans[2].rotate = Some(30.0);
            assert_eq!(hyphen(&e), (x, start, 30.0), "{:?}", e.tspans[0].text_align);
        }
    }

    /// Three tspans, "aa " + "BBBB" (wide) + " cc", wrapping at 120: line 1
    /// is "aa BBBB " in two runs, the bold run at x 30; line 2 is "cc", the
    /// third tspan's tail, at x 0 (its leading space stayed on line 1 as
    /// trailing whitespace). Every x is the layout's own glyph x.
    #[test]
    fn a_wrapped_styled_run_draws_as_runs_cut_at_tspan_boundaries() {
        let m = fixed(10.0);
        let parts = ["aa ", "BBBB", " cc"];
        let content: String = parts.concat();
        let ranges = tspan_ranges(parts);
        assert_eq!(ranges, vec![(0, 3), (3, 7), (7, 10)]);
        let mut widths = vec![10.0; 10];
        for w in &mut widths[3..7] { *w = 20.0; }
        let segs = vec![ParagraphSegment { char_start: 0, char_end: 10, ..ParagraphSegment::default() }];
        let lay = layout_with_paragraphs_widths(&content, 120.0, 16.0, &segs, m.as_ref(), Some(&widths));
        let runs = line_runs(&lay, &content, &ranges);
        let shape: Vec<Vec<(&str, f64, usize)>> = runs.iter()
            .map(|l| l.runs.iter().map(|r| (r.text.as_str(), r.x, r.tspan)).collect())
            .collect();
        assert_eq!(shape, vec![
            vec![("aa ", 0.0, 0), ("BBBB", 30.0, 1), (" ", 110.0, 2)],
            vec![("cc", 0.0, 2)],
        ]);
        assert_eq!(runs[0].baseline_y, lay.lines[0].baseline_y);
        assert_eq!(runs[1].baseline_y, lay.lines[1].baseline_y);
    }

    /// A hard break ends a line without a run of its own, an empty tspan
    /// contributes no run, and a line that is only a hard break has none.
    #[test]
    fn hard_breaks_and_empty_tspans_draw_nothing() {
        let m = fixed(10.0);
        let parts = ["", "ab\n", "", "\ncd"];
        let content: String = parts.concat();
        let ranges = tspan_ranges(parts);
        let n = content.chars().count();
        let segs = vec![ParagraphSegment { char_start: 0, char_end: n, ..ParagraphSegment::default() }];
        let lay = layout_with_paragraphs_widths(&content, 0.0, 16.0, &segs, m.as_ref(), None);
        let runs = line_runs(&lay, &content, &ranges);
        let shape: Vec<Vec<(&str, usize)>> = runs.iter()
            .map(|l| l.runs.iter().map(|r| (r.text.as_str(), r.tspan)).collect())
            .collect();
        assert_eq!(shape, vec![vec![("ab", 1)], vec![], vec![("cd", 3)]]);
    }

    // ── the whole plan, as both renderers draw it (legacy and the walk) ──

    use crate::geometry::element::{CommonProps, TextElem};
    use crate::geometry::tspan::Tspan;

    fn tspan(content: &str, weight: Option<&str>) -> Tspan {
        let mut t = Tspan::default_tspan();
        t.content = content.to_string();
        t.font_weight = weight.map(|w| w.to_string());
        t
    }

    /// Area text with styled runs: wrapper, plain, bold, plain, in a `width` box.
    fn styled_area(width: f64) -> TextElem {
        let mut e = TextElem::from_string(
            1.0, 2.0, "", "Arial", 20.0, "normal", "normal", "none", width, 200.0, None, None,
            CommonProps::default(),
        );
        let mut w = Tspan::default();
        w.jas_role = Some("paragraph".into());
        e.tspans = vec![w, tspan("One fine day ", None), tspan("extraordinarily patiently", Some("bold")), tspan(" sat", None)];
        e
    }

    /// A measurer per face: size / 2 per character, the size in bold. Counts each face it
    /// was asked for, so an arm can see which faces the plan measured.
    fn faces(seen: &std::cell::RefCell<Vec<String>>) -> impl Fn(&RunFace) -> Option<Box<dyn Fn(&str) -> f64>> + '_ {
        move |f: &RunFace| {
            seen.borrow_mut().push(format!("{} {} {} {}", f.style, f.weight, f.size, f.family));
            // Half the size per character, the whole size in bold: 10 and 20
            // at the element's size 20.
            let w = if f.weight == "bold" { f.size } else { f.size / 2.0 };
            Some(Box::new(move |s: &str| s.chars().count() as f64 * w) as Box<dyn Fn(&str) -> f64>)
        }
    }

    /// What the file's placed lines ask ([`layout_as_drawn`]) is where the plan
    /// draws each line: its first letter, its place and its baseline, whatever
    /// moves them.
    #[test]
    fn the_layout_as_drawn_is_the_plans() {
        let base = styled_area(200.0);
        let set = |f: &dyn Fn(&mut TextElem)| { let mut e = base.clone(); f(&mut e); e };
        let mut starts = std::collections::BTreeSet::new();
        for (name, pitch, e) in [
            ("styled", 24.0, set(&|_| {})),
            ("a set leading", 31.0, set(&|e| e.line_height = "31pt".into())),
            ("an auto leading", 30.0, set(&|e| e.tspans[0].jas_auto_leading = Some(150.0))),
            ("tracked", 24.0, set(&|e| e.letter_spacing = "0.2em".into())),
            ("raised and smaller", 16.8, set(&|e| e.baseline_shift = "super".into())),
            ("indented and centred", 24.0, set(&|e| { e.tspans[0].jas_left_indent = Some(30.0); e.tspans[0].text_align = Some("center".into()); })),
            ("flat and tracked", 24.0, set(&|e| { e.tspans[2].font_weight = None; e.letter_spacing = "0.2em".into(); })),
        ] {
            let seen = std::cell::RefCell::new(Vec::new());
            let m = faces(&seen);
            let plan = plan(&e, &m).expect("a plan");
            let layout = layout_as_drawn(&e, &|f| m(f).expect("a measurer"));
            assert_eq!(layout.lines.len(), plan.lines.len(), "{name}");
            let step = plan.lines[1].baseline_y - plan.lines[0].baseline_y;
            assert!((step - pitch).abs() < 1e-9, "{name}: {step}");
            for (l, p) in layout.lines.iter().zip(&plan.lines) {
                assert_eq!((l.start, layout.glyphs[l.glyph_start].x, l.baseline_y), (p.runs[0].start, p.runs[0].x, p.baseline_y), "{name}");
                assert_eq!(layout.glyphs[l.glyph_start].baseline_y, l.baseline_y, "{name}: a letter is on its line");
            }
            starts.insert(layout.lines.iter().map(|l| l.start).collect::<Vec<_>>());
        }
        assert!(starts.len() >= 3, "the cases wrap in different places: {starts:?}");
        // In a face that sets letters closer, each is where its line has it: 0.55 of the
        // size, a capital 0.1 more, and 0.05 less before another letter of its range.
        let mut e = base.clone();
        e.width = 2000.0;
        let kerned = |f: &RunFace| crate::text_measure::kerning_measurer("", f.size);
        let (plan, layout) = (plan(&e, &|f| Some(kerned(f))).expect("a plan"), layout_as_drawn(&e, &kerned));
        let at: Vec<f64> = plan.lines[0].runs.iter().map(|r| r.x).collect();
        // "One fine day " has 7 pairs of letters, "extraordinarily patiently" 22.
        let want = [0.0, 13.0 * 11.0 + 2.0 - 7.0, 38.0 * 11.0 + 2.0 - 29.0];
        assert!(at.len() == 3 && at.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-9), "{at:?} {want:?}");
        for r in &plan.lines[0].runs { assert_eq!(r.x, layout.glyphs[r.start].x, "{}", r.text); }
    }

    fn shape(p: &RunsPlan) -> Vec<Vec<(String, f64, usize)>> {
        p.lines.iter().map(|l| l.runs.iter().map(|r| (r.text.clone(), r.x, r.tspan)).collect()).collect()
    }

    /// The defect `paragraph.align_center_styled_wrap` froze: the styled area
    /// text wraps, each run in its tspan, every x the per-font sum of what
    /// precedes it on its line.
    #[test]
    fn the_plan_wraps_styled_area_text_measuring_each_char_in_its_tspans_face() {
        let seen = std::cell::RefCell::new(Vec::new());
        let wide = plan(&styled_area(2000.0), &faces(&seen)).expect("every face measures");
        assert_eq!(wide.lines.len(), 1, "control: a wide box is one line");
        // " sat" after 13 plain (130) and 25 bold (500) characters.
        assert_eq!(shape(&wide)[0], vec![
            ("One fine day ".to_string(), 0.0, 1),
            ("extraordinarily patiently".to_string(), 130.0, 2),
            (" sat".to_string(), 630.0, 3),
        ]);
        assert!(seen.borrow().iter().any(|f| f == "normal bold 20 Arial"), "the bold tspan's face was measured: {:?}", seen.borrow());

        let narrow = plan(&styled_area(450.0), &faces(&seen)).expect("every face measures");
        assert_eq!(shape(&narrow), vec![
            vec![("One fine day ".to_string(), 0.0, 1), ("extraordinarily ".to_string(), 130.0, 2)],
            vec![("patiently".to_string(), 0.0, 2), (" sat".to_string(), 180.0, 3)],
        ], "the bold run wraps in bold, at bold widths");
        assert!(narrow.lines[1].baseline_y > narrow.lines[0].baseline_y);
        assert_eq!(narrow.lines[0].baseline_y, 16.0, "first baseline at 0.8 x leading (Auto = the size)");
    }

    /// Align center moves the line, a set leading spaces the lines, and a
    /// tspan whose face cannot be measured refuses the whole plan.
    #[test]
    fn the_plan_aligns_takes_the_leading_and_refuses_an_unmeasurable_face() {
        let seen = std::cell::RefCell::new(Vec::new());
        let left = plan(&styled_area(2000.0), &faces(&seen)).unwrap();
        let mut c = styled_area(2000.0);
        c.tspans[0].text_align = Some("center".into());
        let centred = plan(&c, &faces(&seen)).unwrap();
        // The line is 670 wide in a 2000 box: centred, it starts at 665.
        assert_eq!(centred.lines[0].runs[0].x, 665.0, "Align center moves the line: {:?}", centred.lines[0]);
        assert_eq!(left.lines[0].runs[0].x, 0.0);

        let mut lead = styled_area(400.0);
        lead.line_height = "30pt".into();
        let l = plan(&lead, &faces(&seen)).unwrap();
        assert_eq!(l.lines[1].baseline_y - l.lines[0].baseline_y, 30.0, "a set leading is the line pitch");

        let no_bold = |f: &RunFace| if f.weight == "bold" { None } else { faces(&seen)(f) };
        assert!(plan(&styled_area(400.0), &no_bold).is_none(), "an unmeasurable tspan face refuses the plan");
    }

    /// The markers a list paragraph draws come with the plan, at the
    /// paragraph's indent on its first line.
    #[test]
    fn the_plan_carries_the_list_markers() {
        let seen = std::cell::RefCell::new(Vec::new());
        let mut e = styled_area(2000.0);
        e.tspans[0].jas_list_style = Some("bullet-disc".into());
        e.tspans[0].jas_left_indent = Some(12.0);
        let p = plan(&e, &faces(&seen)).unwrap();
        assert_eq!(p.markers.len(), 1, "{:?}", p.markers);
        assert_eq!((p.markers[0].x, p.markers[0].baseline_y), (12.0, p.lines[0].baseline_y));
        let none = plan(&styled_area(2000.0), &faces(&seen)).unwrap();
        assert!(none.markers.is_empty(), "control: no list style, no marker");
    }

    /// A justified line stretches its glue, so a run drawn as one string
    /// would put its later words at the natural space: on a stretched line
    /// each WORD is its own run, at the layout's x. The last line is ragged
    /// (its glue is not stretched) and keeps whole runs.
    #[test]
    fn a_justified_line_draws_each_word_at_its_stretched_x() {
        let seen = std::cell::RefCell::new(Vec::new());
        let mut e = styled_area(450.0);
        e.tspans[0].text_align = Some("justify".into());
        let p = plan(&e, &faces(&seen)).unwrap();
        let got = shape(&p);
        // Line 1: One(30) fine(40) day(30) extraordinarily(300, bold) = 400 of
        // words in 450, so each of the three glues is 50/3.
        let g = 50.0 / 3.0;
        let want0 = [("One", 0.0, 1), ("fine", 30.0 + g, 1), ("day", 70.0 + 2.0 * g, 1), ("extraordinarily", 100.0 + 3.0 * g, 2)];
        assert_eq!(got[0].len(), want0.len(), "one run per word on the stretched line: {got:?}");
        for (r, w) in got[0].iter().zip(want0) {
            assert_eq!((r.0.as_str(), r.2), (w.0, w.2), "{got:?}");
            assert!((r.1 - w.1).abs() < 1e-9, "{} at {} not {}: {got:?}", w.0, r.1, w.1);
        }
        assert_eq!(got[1], vec![("patiently".to_string(), 0.0, 2), (" sat".to_string(), 180.0, 3)],
            "the ragged last line keeps whole runs");
        // CONTROL: the same text unjustified keeps whole runs on line 1.
        let ragged = shape(&plan(&styled_area(450.0), &faces(&seen)).unwrap());
        assert_eq!(ragged[0].len(), 2, "{ragged:?}");
    }

    /// A justified line that fits exactly is not stretched (ratio 0): its
    /// dropped trailing glue leaves a ZERO-width space glyph, which is not a
    /// stretch, so the line keeps its whole run.
    #[test]
    fn an_exactly_fitting_justified_line_keeps_its_whole_run() {
        let seen = std::cell::RefCell::new(Vec::new());
        let mut e = styled_area(90.0);
        e.tspans = vec![e.tspans[0].clone(), tspan("aaaa bbbb cc", None)];
        e.tspans[0].text_align = Some("justify".into());
        let got = shape(&plan(&e, &faces(&seen)).unwrap());
        assert_eq!(got[0], vec![("aaaa bbbb ".to_string(), 0.0, 1)], "{got:?}");
    }

    /// A line broken at a hyphenation point draws a visible hyphen after its
    /// last character, at the layout's hyphen glyph, in that character's
    /// tspan.
    #[test]
    fn a_hyphenated_line_draws_its_hyphen_in_the_broken_words_tspan() {
        let seen = std::cell::RefCell::new(Vec::new());
        let mut e = styled_area(160.0);
        e.tspans = vec![e.tspans[0].clone(), tspan("go ", None), tspan("information", Some("bold"))];
        e.tspans[0].jas_hyphenate = Some(true);
        let p = plan(&e, &faces(&seen)).unwrap();
        let got = shape(&p);
        let last = got[0].last().expect("line 1 has runs");
        assert_eq!((last.0.as_str(), last.2), ("-", 2), "the hyphen ends line 1, in the bold tspan: {got:?}");
        let before = &got[0][got[0].len() - 2];
        let bold_w = before.0.chars().count() as f64 * 20.0;
        assert!((last.1 - (before.1 + bold_w)).abs() < 1e-9, "the hyphen sits right after the broken word: {got:?}");
        assert!(got[1][0].0.chars().all(|c| c.is_alphabetic()), "line 2 carries the rest of the word: {got:?}");
        // Justified too: the composer's hyphen penalty places the glyph.
        let mut both = e.clone();
        both.tspans[0].text_align = Some("justify".into());
        let j = shape(&plan(&both, &faces(&seen)).unwrap());
        let jl = j.iter().find(|l| l.last().is_some_and(|r| r.0 == "-")).expect(&format!("a justified line ends in the hyphen: {j:?}"));
        let jb = &jl[jl.len() - 2];
        assert_eq!(jl.last().unwrap().2, 2, "{j:?}");
        assert!((jl.last().unwrap().1 - (jb.1 + jb.0.chars().count() as f64 * 20.0)).abs() < 1e-9, "{j:?}");
        // CONTROL: no hyphenation, no hyphen run.
        let mut plain = e.clone();
        plain.tspans[0].jas_hyphenate = None;
        assert!(shape(&plan(&plain, &faces(&seen)).unwrap()).iter().flatten().all(|r| r.0 != "-"));
    }
    fn decos(p: &RunsPlan) -> Vec<(DecorationKind, f64, f64, f64)> {
        p.decorations.iter().map(|d| (d.kind, d.x0, d.x1, d.y)).collect()
    }

    /// A tspan's underline is drawn under its own characters only, one line
    /// per laid-out line it reaches, from its first glyph's x to its last
    /// visible glyph's right (a soft wrap's trailing space is not underlined).
    #[test]
    fn a_tspans_underline_follows_its_characters_across_a_wrap() {
        let seen = std::cell::RefCell::new(Vec::new());
        let mut e = styled_area(450.0);
        e.tspans[2].text_decoration = Some(vec!["underline".into()]);
        let p = plan(&e, &faces(&seen)).unwrap();
        let (b0, b1) = (p.lines[0].baseline_y, p.lines[1].baseline_y);
        assert_eq!(decos(&p), vec![
            (DecorationKind::Underline, 130.0, 430.0, b0 + 20.0 * 0.12),
            (DecorationKind::Underline, 0.0, 180.0, b1 + 20.0 * 0.12),
        ], "under \"extraordinarily\" on line 1 and \"patiently\" on line 2");
        assert_eq!(p.decorations[0].thickness, (20.0f64 * 0.07).max(1.0));
        // CONTROL: no decoration anywhere, no lines.
        assert!(plan(&styled_area(450.0), &faces(&seen)).unwrap().decorations.is_empty());
    }

    /// The element's decoration reaches every tspan that does not override
    /// it; an explicit empty override (`Some([])`) cuts the line; a strike is
    /// at baseline - 0.3 x size.
    #[test]
    fn an_element_decoration_is_inherited_and_an_empty_override_cuts_it() {
        let seen = std::cell::RefCell::new(Vec::new());
        let mut e = styled_area(2000.0);
        e.text_decoration = "line-through".into();
        e.tspans[2].text_decoration = Some(vec![]);
        let p = plan(&e, &faces(&seen)).unwrap();
        let b = p.lines[0].baseline_y;
        assert_eq!(decos(&p), vec![
            (DecorationKind::LineThrough, 0.0, 130.0, b - 20.0 * 0.3),
            (DecorationKind::LineThrough, 630.0, 670.0, b - 20.0 * 0.3),
        ], "struck through the plain runs, not the bold one");
        // CONTROL: without the override the strike is continuous.
        let mut whole = styled_area(2000.0);
        whole.text_decoration = "line-through".into();
        assert_eq!(decos(&plan(&whole, &faces(&seen)).unwrap()), vec![(DecorationKind::LineThrough, 0.0, 670.0, b - 20.0 * 0.3)]);
    }

    /// A tspan's own SIZE (Swift's law: each run at its tspan's size on the
    /// element's uniform leading): its characters are measured at that size,
    /// the run draws at it, the baselines do not move, and a decoration is cut
    /// where the size changes, each piece at its own offset and thickness.
    #[test]
    fn a_tspans_size_measures_and_decorates_its_run_on_the_uniform_leading() {
        let seen = std::cell::RefCell::new(Vec::new());
        let mut e = styled_area(2000.0);
        e.tspans[2].font_size = Some(30.0);
        e.text_decoration = "underline".into();
        let p = plan(&e, &faces(&seen)).unwrap();
        // 25 bold characters at 30 each: " sat" at 130 + 750.
        assert_eq!(shape(&p)[0], vec![
            ("One fine day ".to_string(), 0.0, 1),
            ("extraordinarily patiently".to_string(), 130.0, 2),
            (" sat".to_string(), 880.0, 3),
        ]);
        assert_eq!(p.lines[0].baseline_y, 16.0, "the leading is the element's, not the run's");
        let b = p.lines[0].baseline_y;
        let d: Vec<(f64, f64, f64, f64)> = p.decorations.iter().map(|d| (d.x0, d.x1, d.y, d.thickness)).collect();
        assert_eq!(d, vec![
            (0.0, 130.0, b + 20.0 * 0.12, (20.0f64 * 0.07).max(1.0)),
            (130.0, 880.0, b + 30.0 * 0.12, (30.0f64 * 0.07).max(1.0)),
            (880.0, 920.0, b + 20.0 * 0.12, (20.0f64 * 0.07).max(1.0)),
        ], "the underline is cut where the size changes");
    }

    /// A case transform (the element's, or a tspan's own over it; small caps
    /// draws as uppercase, the flat path's placeholder) changes the characters
    /// the plan MEASURES and DRAWS, as Swift's per-run transform does. Here a
    /// capital measures 20 and anything else 10, so the widths prove the
    /// measurement was taken on the transformed text.
    #[test]
    fn a_case_transform_is_measured_and_drawn_per_tspan() {
        let caps = |_: &RunFace| Some(Box::new(|s: &str| s.chars().map(|c| if c.is_uppercase() { 20.0 } else { 10.0 }).sum::<f64>()) as Box<dyn Fn(&str) -> f64>);
        let mut e = styled_area(2000.0);
        e.text_transform = "uppercase".into();
        e.tspans[2].text_transform = Some("none".into());
        e.tspans[3].font_variant = Some("small-caps".into());
        e.tspans[3].text_transform = Some("none".into());
        let p = plan(&e, &caps).unwrap();
        // "ONE FINE DAY ": 10 capitals and 3 spaces = 230; then 25 lower-case.
        assert_eq!(shape(&p)[0], vec![
            ("ONE FINE DAY ".to_string(), 0.0, 1),
            ("extraordinarily patiently".to_string(), 230.0, 2),
            (" SAT".to_string(), 480.0, 3),
        ]);
        // A transform that changes the character count still transforms:
        // "ß" uppercases to "SS", matching the flat path and Swift.
        let mut sharp = styled_area(2000.0);
        sharp.text_transform = "uppercase".into();
        sharp.tspans[3].content = " straße".into();
        let q = shape(&plan(&sharp, &caps).unwrap());
        assert_eq!(q[0].last().unwrap().0, " STRASSE", "{q:?}");
        assert_eq!(q[0][0].0, "ONE FINE DAY ", "and the other tspans still transform: {q:?}");
        // CONTROL: no transform, the text as written.
        let plain = plan(&styled_area(2000.0), &caps).unwrap();
        assert_eq!(shape(&plain)[0][0], ("One fine day ".to_string(), 0.0, 1));
        assert_eq!(shape(&plain)[0][1].1, 140.0, "the capital O measures 20, the rest 10");
    }

    /// An element baseline shift (Swift's and the flat path's law): super and
    /// sub draw at 0.7 x the size (a tspan's OWN size is not scaled), the
    /// leading follows the scaled size, and every baseline moves from 0.8 of the
    /// full size: super up 0.35 x size, sub down 0.2 x size, `Npt` up N at full size. Each run
    /// carries the size it draws at.
    #[test]
    fn an_element_baseline_shift_scales_and_moves_the_plan() {
        let seen = std::cell::RefCell::new(Vec::new());
        let mut e = styled_area(2000.0);
        e.baseline_shift = "super".into();
        let p = plan(&e, &faces(&seen)).unwrap();
        // Size 14: 7 per plain character, 14 per bold one.
        assert_eq!(shape(&p)[0], vec![
            ("One fine day ".to_string(), 0.0, 1),
            ("extraordinarily patiently".to_string(), 91.0, 2),
            (" sat".to_string(), 441.0, 3),
        ]);
        assert!(p.lines[0].runs.iter().all(|r| r.size == 14.0), "{:?}", p.lines[0].runs);
        assert!((p.lines[0].baseline_y - (20.0 * 0.8 - 20.0 * 0.35)).abs() < 1e-9, "{}", p.lines[0].baseline_y);
        // A marker and a decoration move and scale with it.
        let mut deco = e.clone();
        deco.tspans[0].jas_list_style = Some("bullet-disc".into());
        deco.text_decoration = "underline".into();
        let d = plan(&deco, &faces(&seen)).unwrap();
        let b = d.lines[0].baseline_y;
        assert_eq!((d.markers[0].baseline_y, d.markers[0].size), (b, 14.0), "{:?}", d.markers);
        assert!((d.decorations[0].y - (b + 14.0 * 0.12)).abs() < 1e-9 && d.decorations[0].thickness == (14.0f64 * 0.07).max(1.0), "{:?}", d.decorations);
        // A tspan's own size is not scaled.
        let mut own = e.clone();
        own.tspans[2].font_size = Some(30.0);
        assert_eq!(plan(&own, &faces(&seen)).unwrap().lines[0].runs[1].size, 30.0);
        // Sub, and a numeric shift at full size.
        let mut sub = styled_area(2000.0);
        sub.baseline_shift = "sub".into();
        assert!((plan(&sub, &faces(&seen)).unwrap().lines[0].baseline_y - (20.0 * 0.8 + 20.0 * 0.2)).abs() < 1e-9);
        let mut pt = styled_area(2000.0);
        pt.baseline_shift = "3pt".into();
        let q = plan(&pt, &faces(&seen)).unwrap();
        assert!((q.lines[0].baseline_y - (16.0 - 3.0)).abs() < 1e-9 && q.lines[0].runs[0].size == 20.0);
        // CONTROL: no shift, the size and baseline as written.
        let none = plan(&styled_area(2000.0), &faces(&seen)).unwrap();
        assert_eq!((none.lines[0].baseline_y, none.lines[0].runs[0].size), (16.0, 20.0));
    }

    fn spacing(p: &RunsPlan) -> f64 { p.lines[0].runs[0].spacing }

    /// The shared cases of how a piece is drawn (TEXT.md).
    #[test]
    fn a_piece_is_drawn_as_the_shared_cases_say() {
        let data: serde_json::Value = serde_json::from_str(include_str!(concat!("../../../test_fixtures/", "text_pieces/looks.json"))).unwrap();
        let cases = data["cases"].as_array().unwrap();
        assert!(cases.len() >= 24);
        for c in cases {
            let mut e = styled_area(2000.0);
            let said = |k: &str| c["text"][k].as_str().unwrap_or("").to_string();
            (e.baseline_shift, e.kerning, e.letter_spacing) = (said("baseline_shift"), said("jas_kerning_mode"), said("letter_spacing"));
            (e.horizontal_scale, e.vertical_scale) = (said("horizontal_scale"), said("vertical_scale"));
            let own = |k: &str| c["piece"][k].as_f64();
            let t = crate::geometry::tspan::Tspan {
                font_size: own("font_size"), baseline_shift: own("baseline_shift"), letter_spacing: own("letter_spacing"),
                horizontal_scale: own("horizontal_scale"), vertical_scale: own("vertical_scale"),
                jas_script: c["piece"]["jas_script"].as_str().map(String::from),
                jas_kerning_mode: c["piece"]["jas_kerning_mode"].as_str().map(String::from),
                ..Default::default()
            };
            let (scale, dy) = baseline_shift(&e).unwrap();
            let size = run_face(&e, &t, scale).size;
            let (h, v) = run_scale(&e, &t);
            let got = [size, run_dy(&e, &t, dy), h, v, run_spacing(&t, size, spacings_px(&e, e.font_size * scale))];
            for (key, got) in ["size", "down", "h", "v", "spacing"].into_iter().zip(got) {
                let want = c[key].as_f64().unwrap();
                assert!((got - want).abs() < 1e-9, "{}: {key} is {got}, want {want}", c["name"]);
            }
        }
    }

    /// The script, the scales and the spacing of a range are in its widths, in its runs
    /// and in the line it wears, and the letters after it stand behind it.
    #[test]
    fn a_range_of_its_own_script_and_scales_is_laid_out_and_worn_so() {
        use crate::geometry::tspan::Tspan;
        let piece = |c: &str| Tspan { content: c.into(), ..Default::default() };
        let mut e = styled_area(2000.0);
        e.tspans = vec![
            piece("ab"),
            Tspan { jas_script: Some("super".into()), horizontal_scale: Some(200.0), vertical_scale: Some(50.0),
                letter_spacing: Some(0.5), text_decoration: Some(vec!["underline".into()]), ..piece("cd") },
            piece("ef"),
        ];
        // Half the size for each letter: 10 each, and in the range 7 and 7 of spacing, doubled.
        let halves = |f: &RunFace| Some(fixed(f.size / 2.0));
        let p = plan(&e, &halves).unwrap();
        let runs = &p.lines[0].runs;
        assert_eq!(runs.iter().map(|r| (r.text.as_str(), r.x)).collect::<Vec<_>>(), [("ab", 0.0), ("cd", 20.0), ("ef", 76.0)]);
        assert_eq!((runs[1].size, runs[1].dy, runs[1].h, runs[1].v, runs[1].spacing), (14.0, -7.0, 2.0, 0.5, 7.0));
        let line = &p.decorations[0];
        assert_eq!((line.x0, line.x1, line.origin_y, line.h, line.v), (20.0, 76.0, 9.0, 2.0, 0.5));
        assert!((line.y - (9.0 + 14.0 * 0.12)).abs() < 1e-9, "{}", line.y);
        // A narrow box breaks where the widened letters no longer fit.
        e.tspans[1].content = "c d".into();
        e.width = 60.0;
        assert_eq!(plan(&e, &halves).unwrap().lines.len(), 2);
        // A moved text has the same piece, its frame scaled.
        e.width = 0.0; e.height = 0.0;
        e.tspans[0].dx = Some(0.0);
        let moved = moved_ranges(&e, &|f| fixed(f.size / 2.0));
        assert_eq!((moved[1].size, moved[1].transform.a, moved[1].transform.d, moved[1].transform.f), (14.0, 2.0, 0.5, 9.0));
        assert_eq!(moved[2].transform.e, 20.0 + 3.0 * 7.0 * 2.0);
    }

    /// Along a path a range has its own spacing too.
    #[test]
    fn a_range_on_a_path_has_its_own_spacing() {
        use crate::geometry::tspan::Tspan;
        let mut e = crate::geometry::element::TextPathElem::from_string(
            vec![crate::geometry::element::PathCommand::MoveTo { x: 0.0, y: 0.0 }, crate::geometry::element::PathCommand::LineTo { x: 500.0, y: 0.0 }],
            "abcd", 0.0, "Helvetica", 20.0, "normal", "normal", "none", None, None, Default::default());
        e.letter_spacing = "0.1em".into();
        e.tspans = vec![Tspan { content: "ab".into(), jas_kerning_mode: Some("0.4em".into()), ..Default::default() },
            Tspan { content: "cd".into(), letter_spacing: Some(0.0), ..Default::default() }];
        let widths = path_letter_widths(&e, &|_| fixed(10.0));
        assert_eq!(widths, [(10.0, 10.0), (10.0, 10.0), (10.0, 0.0), (10.0, 0.0)]);
        let drawn = along_path(&e, &|_| Some(fixed(10.0))).unwrap();
        assert_eq!(drawn.iter().map(|l| l.spacing).collect::<Vec<_>>(), [10.0, 10.0, 0.0, 0.0]);
    }

    /// Tracking and numeric kerning (the flat path's and Swift's law: one
    /// uniform advance, (tracking + kerning) in em x the size, after every
    /// character) are IN the layout: each character's width carries it, so a
    /// tracked line wraps and aligns at the width it is drawn at. The plan
    /// carries the advance for the renderer to draw with.
    #[test]
    fn tracking_and_kerning_are_in_the_layout_and_the_draw() {
        let seen = std::cell::RefCell::new(Vec::new());
        let mut e = styled_area(2000.0);
        e.letter_spacing = "0.06em".into();
        e.kerning = "0.04em".into();
        let p = plan(&e, &faces(&seen)).unwrap();
        // 0.1 em at size 20 = 2 per character: plain 12, bold 22.
        assert!((spacing(&p) - 2.0).abs() < 1e-9, "{}", spacing(&p));
        let got = shape(&p)[0].clone();
        assert_eq!(got.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(), ["One fine day ", "extraordinarily patiently", " sat"]);
        assert!((got[1].1 - 156.0).abs() < 1e-9 && (got[2].1 - 706.0).abs() < 1e-9, "{got:?}");
        // A super shift scales the advance with the size.
        let mut sup = e.clone();
        sup.baseline_shift = "super".into();
        assert!((plan(&sup, &faces(&seen)).unwrap().lines[0].runs[0].spacing - 1.4).abs() < 1e-9);
        // CONTROL: none set, no advance and the widths as measured.
        let none = plan(&styled_area(2000.0), &faces(&seen)).unwrap();
        assert_eq!((spacing(&none), shape(&none)[0][1].1), (0.0, 130.0));
        // A value that does not read refuses the plan rather than guess.
        let mut bad = styled_area(2000.0);
        bad.kerning = "tight".into();
        assert!(plan(&bad, &faces(&seen)).is_none());
        // The kerning words can be read, in any case, and add nothing.
        for word in ["Auto", "Optical", "metrics"] {
            let mut e = styled_area(2000.0);
            e.kerning = word.into();
            let p = plan(&e, &faces(&seen)).unwrap_or_else(|| panic!("{word} has a plan"));
            assert_eq!((spacing(&p), shape(&p)), (0.0, shape(&none)), "{word}");
        }
    }

    /// On a justified line the underline spans the STRETCHED glue, not the
    /// natural width: one line from the first word to the last.
    #[test]
    fn an_underline_spans_a_justified_lines_stretched_glue() {
        let seen = std::cell::RefCell::new(Vec::new());
        let mut e = styled_area(450.0);
        e.tspans[0].text_align = Some("justify".into());
        e.text_decoration = "underline".into();
        let p = plan(&e, &faces(&seen)).unwrap();
        let d = decos(&p);
        assert_eq!((d[0].1, d[0].2), (0.0, 450.0), "line 1 is underlined edge to edge: {d:?}");
    }

    /// Point text under an anchor: each line moves left by `anchor_shift` of
    /// the width it draws (its characters' widths, its hard break excluded),
    /// so a middle line centres on `x` and an end line ends there. Its
    /// decorations move with it; a list marker stays at its indent, as the
    /// layout path and Swift place it. Area text ignores the anchor.
    #[test]
    fn a_point_texts_anchor_moves_each_line_by_its_own_width() {
        let seen = std::cell::RefCell::new(Vec::new());
        let point = |anchor: &str| {
            let mut e = TextElem::from_string(
                1.0, 2.0, "", "Arial", 20.0, "normal", "normal", "none", 0.0, 0.0, None, None,
                CommonProps::default(),
            );
            let mut w = Tspan::default();
            w.jas_role = Some("paragraph".into());
            w.jas_list_style = Some("bullet-disc".into());
            w.jas_left_indent = Some(12.0);
            e.tspans = vec![w, tspan("ab\n", None), tspan("cdef", Some("bold"))];
            e.text_decoration = "underline".into();
            e.text_anchor = anchor.into();
            e
        };
        let xs = |p: &RunsPlan| shape(p).iter().map(|l| l.iter().map(|r| r.1).collect::<Vec<_>>()).collect::<Vec<_>>();
        // "ab" is 2 x 10 wide, "cdef" 4 x 20 (bold): each line by its own width.
        let start = plan(&point(""), &faces(&seen)).unwrap();
        // The list indent puts both lines at 24; the anchor moves them from there.
        assert_eq!(xs(&start), vec![vec![24.0], vec![24.0]]);
        let middle = plan(&point("middle"), &faces(&seen)).unwrap();
        assert_eq!(xs(&middle), vec![vec![14.0], vec![-16.0]]);
        let end = plan(&point("end"), &faces(&seen)).unwrap();
        assert_eq!(xs(&end), vec![vec![4.0], vec![-56.0]]);
        // The underline moves with its line.
        let spans = |p: &RunsPlan| decos(p).iter().map(|d| (d.1, d.2)).collect::<Vec<_>>();
        assert_eq!(spans(&start), vec![(24.0, 44.0), (24.0, 104.0)]);
        assert_eq!(spans(&middle), vec![(14.0, 34.0), (-16.0, 64.0)]);
        // A marker stays at its indent, whatever the anchor.
        assert!(!start.markers.is_empty(), "the fixture must place a marker");
        assert_eq!(middle.markers, start.markers);
        assert_eq!(end.markers, start.markers);
        // An unknown anchor is the default.
        assert_eq!(plan(&point("bogus"), &faces(&seen)).unwrap(), start);
        // Area text ignores the anchor.
        let mut area = styled_area(450.0);
        let plain = plan(&area, &faces(&seen)).unwrap();
        area.text_anchor = "end".into();
        assert_eq!(plan(&area, &faces(&seen)).unwrap(), plain);
    }

    /// A tspan's own baseline shift (pt, + is up) moves its run's baseline
    /// only, unscaled, as Swift's per-run `baselineOffset` and legacy's
    /// segmented path draw it: the run carries `dy`, every other run 0. The
    /// layout, the x positions and the line baselines do not move.
    #[test]
    fn a_tspans_own_baseline_shift_moves_its_run_only() {
        let seen = std::cell::RefCell::new(Vec::new());
        let plain = plan(&styled_area(2000.0), &faces(&seen)).unwrap();
        let mut e = styled_area(2000.0);
        e.tspans[2].baseline_shift = Some(3.0);
        let p = plan(&e, &faces(&seen)).unwrap();
        let dys: Vec<(usize, f64)> = p.lines[0].runs.iter().map(|r| (r.tspan, r.dy)).collect();
        assert_eq!(dys, vec![(1, 0.0), (2, -3.0), (3, 0.0)]);
        assert_eq!(shape(&p), shape(&plain), "x and text do not move");
        assert_eq!(p.lines[0].baseline_y, plain.lines[0].baseline_y);
        // Under an element super shift the tspan's own shift is NOT scaled.
        e.baseline_shift = "super".into();
        let sup = plan(&e, &faces(&seen)).unwrap();
        assert_eq!(sup.lines[0].runs[1].dy, -3.0);
        // CONTROL: no own shift, every run at 0.
        assert!(plain.lines.iter().flat_map(|l| &l.runs).all(|r| r.dy == 0.0));
    }

    /// A tspan's own rotation (degrees, + clockwise; TSPAN.md "Rotation"):
    /// each of its glyphs rotates about its own baseline origin and the pen
    /// advances un-rotated, so the plan cuts the tspan's runs into one run
    /// per character at the layout's own glyph x, each carrying the angle.
    /// Other tspans keep whole runs at 0; the layout does not move.
    #[test]
    fn a_tspans_rotation_draws_each_of_its_glyphs_at_the_layouts_x() {
        let seen = std::cell::RefCell::new(Vec::new());
        let plain = plan(&styled_area(2000.0), &faces(&seen)).unwrap();
        let mut e = styled_area(2000.0);
        e.tspans[3].rotate = Some(15.0);
        let p = plan(&e, &faces(&seen)).unwrap();
        let got: Vec<(String, f64, usize, f64)> = p.lines[0].runs.iter()
            .map(|r| (r.text.clone(), r.x, r.tspan, r.rotate)).collect();
        // " sat" starts at 130 + 25 x 20 = 630, each character 10 wide.
        let mut want = vec![
            ("One fine day ".to_string(), 0.0, 1, 0.0),
            ("extraordinarily patiently".to_string(), 130.0, 2, 0.0),
        ];
        for (k, c) in " sat".chars().enumerate() {
            want.push((c.to_string(), 630.0 + 10.0 * k as f64, 3, 15.0));
        }
        assert_eq!(got, want);
        assert_eq!(p.lines.len(), plain.lines.len());
        assert_eq!(p.lines[0].baseline_y, plain.lines[0].baseline_y);
        // CONTROL: no rotation, whole runs, every angle 0.
        assert_eq!(plain.lines[0].runs.len(), 3);
        assert!(plain.lines.iter().flat_map(|l| &l.runs).all(|r| r.rotate == 0.0));
    }

    /// The ELEMENT's rotation is every glyph's (the Character panel on the
    /// whole text), and a tspan's own rotation overrides it for its glyphs
    /// (a tspan's `None` inherits): each glyph its own run, at the layout's
    /// x. A rotation that does not read gives no plan rather than a guess.
    #[test]
    fn an_element_rotation_turns_every_glyph_and_a_tspans_own_overrides_it() {
        let seen = std::cell::RefCell::new(Vec::new());
        let mut e = styled_area(2000.0);
        e.rotate = "20".into();
        e.tspans[3].rotate = Some(-5.0);
        let p = plan(&e, &faces(&seen)).unwrap();
        let runs = &p.lines[0].runs;
        let total: usize = ["One fine day ", "extraordinarily patiently", " sat"].iter().map(|t| t.chars().count()).sum();
        assert_eq!(runs.len(), total, "one run per glyph");
        assert!(runs.iter().all(|r| r.text.chars().count() == 1));
        let angles: Vec<f64> = runs.iter().map(|r| r.rotate).collect();
        assert!(angles[..total - 4].iter().all(|&a| a == 20.0) && angles[total - 4..].iter().all(|&a| a == -5.0), "{angles:?}");
        assert_eq!((runs[13].text.as_str(), runs[13].x), ("e", 130.0), "the bold run's first glyph at its layout x");
        let mut bad = styled_area(2000.0);
        bad.rotate = "tilt".into();
        assert!(plan(&bad, &faces(&seen)).is_none());
    }

    /// A decoration is drawn in its GLYPH's frame (TSPAN.md "Decoration beside
    /// a shift or a turn"; measured in two browser engines, Blink and
    /// WebKit, on the same SVG, which agree): it moves with its run's baseline
    /// shift whether the element or the tspan declares it, and under a turned
    /// glyph each glyph's piece turns with it about the glyph's baseline
    /// origin. The stroke is cut wherever the shift or the angle changes.
    #[test]
    fn a_decoration_follows_its_glyphs_shift_and_turn() {
        let seen = std::cell::RefCell::new(Vec::new());
        let full = |p: &RunsPlan| -> Vec<(DecorationKind, f64, f64, f64, f64, f64)> {
            p.decorations.iter().map(|d| (d.kind, d.x0, d.x1, d.y, d.rotate, d.origin_y)).collect()
        };
        let mut flat = styled_area(2000.0);
        flat.text_decoration = "underline".into();
        let flat_plan = plan(&flat, &faces(&seen)).unwrap();
        let b = flat_plan.lines[0].baseline_y;
        let u = 20.0 * 0.12;
        assert_eq!(full(&flat_plan), vec![(DecorationKind::Underline, 0.0, 670.0, b + u, 0.0, b)], "control: one stroke");
        // The ELEMENT's underline, the bold tspan raised 3 pt: its piece rises.
        let mut inherited = flat.clone();
        inherited.tspans[2].baseline_shift = Some(3.0);
        assert_eq!(full(&plan(&inherited, &faces(&seen)).unwrap()), vec![
            (DecorationKind::Underline, 0.0, 130.0, b + u, 0.0, b),
            (DecorationKind::Underline, 130.0, 630.0, b - 3.0 + u, 0.0, b - 3.0),
            (DecorationKind::Underline, 630.0, 670.0, b + u, 0.0, b),
        ], "the element's underline follows a tspan's shift");
        // The tspan's OWN underline, raised: it rises with its run.
        let mut own = styled_area(2000.0);
        own.tspans[2].text_decoration = Some(vec!["underline".into()]);
        own.tspans[2].baseline_shift = Some(-2.0);
        assert_eq!(full(&plan(&own, &faces(&seen)).unwrap()),
            vec![(DecorationKind::Underline, 130.0, 630.0, b + 2.0 + u, 0.0, b + 2.0)]);
        // A turned tspan (" sat", 630..670, each glyph 10 wide): one piece per
        // glyph, each turned about its own baseline origin.
        let mut turned = flat.clone();
        turned.tspans[3].rotate = Some(-5.0);
        let mut want = vec![(DecorationKind::Underline, 0.0, 630.0, b + u, 0.0, b)];
        for k in 0..4 {
            let x = 630.0 + 10.0 * k as f64;
            want.push((DecorationKind::Underline, x, x + 10.0, b + u, -5.0, b));
        }
        assert_eq!(full(&plan(&turned, &faces(&seen)).unwrap()), want);
        // A turned AND shifted glyph: its origin is the shifted baseline.
        turned.tspans[3].baseline_shift = Some(4.0);
        let got = full(&plan(&turned, &faces(&seen)).unwrap());
        assert_eq!(got[1], (DecorationKind::Underline, 630.0, 640.0, b - 4.0 + u, -5.0, b - 4.0), "{got:?}");
        // The element's own rotation turns every glyph's piece.
        let mut all = flat.clone();
        all.rotate = "20".into();
        let got = full(&plan(&all, &faces(&seen)).unwrap());
        assert_eq!(got.len(), 42, "one piece per glyph: {got:?}");
        assert!(got.iter().all(|d| d.4 == 20.0 && d.5 == b));
    }

    /// A rotated glyph moves with its line's anchor: point text "ab" + "cd"
    /// (rotated), end-anchored, is 40 wide, so its glyphs sit at -20 and -10.
    #[test]
    fn a_rotated_glyph_moves_with_its_lines_anchor() {
        let seen = std::cell::RefCell::new(Vec::new());
        let mut e = TextElem::from_string(
            1.0, 2.0, "", "Arial", 20.0, "normal", "normal", "none", 0.0, 0.0, None, None,
            CommonProps::default(),
        );
        e.tspans = vec![tspan("ab\n", None), tspan("ab", None), tspan("cd", None)];
        e.tspans[2].rotate = Some(-30.0);
        e.text_anchor = "end".into();
        let p = plan(&e, &faces(&seen)).unwrap();
        let got: Vec<(String, f64, f64)> = p.lines[1].runs.iter().map(|r| (r.text.clone(), r.x, r.rotate)).collect();
        assert_eq!(got, vec![("ab".into(), -40.0, 0.0), ("c".into(), -20.0, -30.0), ("d".into(), -10.0, -30.0)]);
    }

    /// Row 625: CaseMap table covering lowercase expansion (`İ` -> 2 chars in Rust),
    /// `font-variant="small-caps"`, per-tspan case overrides, and `to_source`
    /// snapping from inside 2-char (`ß` -> `SS`) and 3-char (`ﬃ` -> `FFI`) expansions.
    #[test]
    fn row625_case_map_table() {
        // 1. Lowercase expansion: U+0130 ('İ') lowercases to 2 Rust chars ('i' + U+0307).
        let lower_spans = [tspan("İa", None)];
        let lower = CaseMap::from_tspans(&lower_spans, "lowercase", "normal");
        assert_eq!((lower.to_drawn(0), lower.to_drawn(1), lower.to_drawn(2)), (0, 2, 3));
        assert_eq!((lower.to_source(0), lower.to_source(1), lower.to_source(2), lower.to_source(3)), (0, 1, 1, 2));

        // 2. Small-caps (`font-variant="small-caps"`, `text-transform="none"`): 'ß' -> "SS".
        let sc_spans = [tspan("ßa", None)];
        let sc = CaseMap::from_tspans(&sc_spans, "none", "small-caps");
        assert_eq!((sc.to_drawn(0), sc.to_drawn(1), sc.to_drawn(2)), (0, 2, 3));
        assert_eq!((sc.to_source(0), sc.to_source(2), sc.to_source(3)), (0, 1, 2));

        // 3. Per-tspan case overrides: word's own text_transform and font_variant
        //    win over the enclosing text's.
        let mut upper_word = tspan("ßb", None);
        upper_word.text_transform = Some("uppercase".into());
        let word_up = CaseMap::from_tspans(&[tspan("a", None), upper_word], "none", "normal");
        assert_eq!((word_up.to_drawn(0), word_up.to_drawn(1), word_up.to_drawn(2), word_up.to_drawn(3)), (0, 1, 3, 4));
        assert_eq!((word_up.to_source(1), word_up.to_source(3), word_up.to_source(4)), (1, 2, 3));

        let mut sc_word = tspan("ßb", None);
        sc_word.font_variant = Some("small-caps".into());
        let word_sc = CaseMap::from_tspans(&[tspan("a", None), sc_word], "none", "normal");
        assert_eq!((word_sc.to_drawn(1), word_sc.to_drawn(2), word_sc.to_drawn(3)), (1, 3, 4));

        let mut plain_word = tspan("ßb", None);
        plain_word.text_transform = Some("none".into());
        let word_plain = CaseMap::from_tspans(&[tspan("ß", None), plain_word], "uppercase", "normal");
        assert_eq!((word_plain.to_drawn(0), word_plain.to_drawn(1), word_plain.to_drawn(2), word_plain.to_drawn(3)), (0, 2, 3, 4));

        // 4. `to_source` from inside an expanded letter:
        //    - 2-char expansion ("aßb" -> "ASSB"): drawn 2 is midpoint inside 'ß' (lo=1, hi=3)
        //      and must snap forward to 2 (not always back to start 1).
        //    - 3-char expansion ("ﬃ" -> "FFI"): drawn 1 is closer to start (0), drawn 2 to end (1).
        let two = CaseMap::from_tspans(&[tspan("aßb", None)], "uppercase", "normal");
        assert_eq!(two.to_source(0), 0);
        assert_eq!(two.to_source(1), 1);
        assert_eq!(two.to_source(2), 2);
        assert_eq!(two.to_source(3), 2);
        assert_eq!(two.to_source(4), 3);

        let three = CaseMap::from_tspans(&[tspan("ﬃ", None)], "uppercase", "normal");
        assert_eq!((three.to_drawn(0), three.to_drawn(1)), (0, 3));
        assert_eq!((three.to_source(0), three.to_source(1), three.to_source(2), three.to_source(3)), (0, 0, 1, 1));
    }

    #[test]
    fn moved_hit_test_never_lands_inside_grapheme_cluster() {
        // Row 708: pressing on a nudged/rotated text never lands inside a cluster.
        use unicode_segmentation::UnicodeSegmentation;
        let mut e = TextElem::from_string(
            0.0, 0.0, "", "Arial", 20.0, "normal", "normal", "none", 0.0, 0.0, None, None,
            CommonProps::default(),
        );
        let mut sp = tspan("👨\u{200d}👩\u{200d}👧a", None);
        sp.dx = Some(0.5);
        e.tspans = vec![sp];
        let measurer = |_f: &RunFace| -> Box<dyn Fn(&str) -> f64> {
            Box::new(|s: &str| s.graphemes(true).count() as f64 * 12.0)
        };
        let ranges = moved_ranges(&e, &measurer);
        let bounds = [0usize, 5, 6];
        // dx = 0.5 * 20 = 10px; emoji spans [10, 22], 'a' spans [22, 34].
        let mut x = 8.0;
        while x <= 36.0 {
            let idx = moved_hit_test(&e, &ranges, x, 10.0);
            assert!(bounds.contains(&idx), "moved x={x}: hit_test={idx}, valid={bounds:?}");
            x += 0.5;
        }
        assert_eq!(moved_hit_test(&e, &ranges, 13.0, 10.0), 0);
        assert_eq!(moved_hit_test(&e, &ranges, 19.0, 10.0), 5);

        // A letter set in two ranges, `xe` and its accent with `a`: no place between
        // the two parts. The accent's part, wide here, is wholly after the letter.
        let mut first = tspan("xe", None);
        first.dx = Some(0.5);
        e.tspans = vec![first, tspan("\u{0301}a", None)];
        let ranges = moved_ranges(&e, &measurer);
        // x [10, 22], e [22, 34], the accent [34, 46], a [46, 58].
        for (x, want) in [(13.0, 0), (19.0, 1), (25.0, 1), (31.0, 3), (37.0, 3), (43.0, 3), (49.0, 3), (55.0, 4)] {
            assert_eq!(moved_hit_test(&e, &ranges, x, 10.0), want, "a letter in two ranges, x={x}");
        }
    }
}
