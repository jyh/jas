//! Which pages a print job has, and on what paper they lie (specification/EXPORT.md,
//! The pages): what the PDF ([`super::pdf`]) and the Print dialog's picture
//! (`crate::canvas::page_picture`) both draw. Swift's twin is `PrintPages.swift`.

use std::rc::Rc;

use crate::document::artboard::{Artboard, ArtboardFill};
use crate::document::document::Document;
use crate::document::print_preferences::{
    ArtboardRangeMode, MarksAndBleed, MediaSize, Orientation, OutputMode, PrintLayers, ScalingMode,
};
use crate::geometry::element::*;

/// Length of a single trim mark in points. Standard print convention.
const TRIM_MARK_LENGTH: f64 = 12.0;
/// Radius of the registration mark circle (with cross inscribed).
const REG_MARK_RADIUS: f64 = 4.0;
/// Edge of one color-bar swatch in points.
const COLOR_BAR_SWATCH: f64 = 10.0;


/// A poster is no larger than so many sheets each way.
const MOST_SHEETS: f64 = 20.0;

/// One sheet of paper, and where a page lies on it.
#[derive(Debug, Clone)]
pub struct Sheet {
    /// Its page, as an index into [`pages`].
    pub page: usize,
    pub w: f64,
    pub h: f64,
    /// How much larger the whole page is on the paper, its bleed and marks with it.
    pub scale: f64,
    /// Where the page's upper left corner is, from the paper's, to the right and down.
    pub x: f64,
    pub y: f64,
}

impl Sheet {
    /// From the page, y up from its lower left corner, to the sheet, y up likewise.
    pub fn place(&self, page: &Page) -> Transform {
        Transform { a: self.scale, b: 0.0, c: 0.0, d: self.scale, e: self.x, f: self.h - self.y - page.h * self.scale }
    }
}

/// The sheets of the job in their order.
pub fn sheets(doc: &Document, pages: &[Page]) -> Vec<Sheet> {
    let mut all: Vec<Sheet> = pages.iter().enumerate().flat_map(|(i, page)| sheets_of(doc, i, page)).collect();
    if doc.print_preferences.reverse_order {
        all.reverse();
    }
    all
}

fn sheets_of(doc: &Document, i: usize, page: &Page) -> Vec<Sheet> {
    let p = &doc.print_preferences;
    let (w, h) = (page.w, page.h);
    let tiled = p.scaling_mode == ScalingMode::Tile;
    let enlarged = if tiled && p.custom_scale > 0.0 { p.custom_scale / 100.0 } else { 1.0 };
    let whole = |scale: f64| vec![Sheet { page: i, w: w * scale, h: h * scale, scale, x: 0.0, y: 0.0 }];
    let Some(upright) = paper(doc) else { return whole(enlarged) };
    let turned = (upright.1, upright.0);
    // Larger is better, then fewer.
    let better = |of: &dyn Fn((f64, f64)) -> (f64, usize)| {
        let (a, b) = (of(upright), of(turned));
        let other = match p.orientation { Orientation::Portrait => upright, Orientation::Landscape => turned };
        if !p.auto_rotate || a == b { other } else if a.0 > b.0 || (a.0 == b.0 && a.1 < b.1) { upright } else { turned }
    };
    if tiled {
        let laid = |(pw, ph): (f64, f64)| {
            let (ov_w, ov_h) = (p.tile_overlap_h.max(0.0).min(pw / 2.0), p.tile_overlap_v.max(0.0).min(ph / 2.0));
            let (step_w, step_h) = (pw - ov_w, ph - ov_h);
            let scale = enlarged.min((MOST_SHEETS * step_w + ov_w) / w).min((MOST_SHEETS * step_h + ov_h) / h);
            let many = |all: f64, over: f64, step: f64| ((all - over - 0.01) / step).ceil().clamp(1.0, MOST_SHEETS) as usize;
            (scale, many(w * scale, ov_w, step_w), many(h * scale, ov_h, step_h), step_w, step_h)
        };
        let (pw, ph) = better(&|paper| { let l = laid(paper); (l.0, l.1 * l.2) });
        let (scale, across, down, step_w, step_h) = laid((pw, ph));
        return (0..down).flat_map(|row| (0..across).map(move |col| Sheet {
            page: i, w: pw, h: ph, scale, x: -(col as f64) * step_w, y: -(row as f64) * step_h,
        })).collect();
    }
    let fits = |(pw, ph): (f64, f64)| (pw / w).min(ph / h).min(1.0);
    let (pw, ph) = better(&|paper| (fits(paper), 0));
    let scale = if p.scaling_mode == ScalingMode::FitToPage { fits((pw, ph)) } else { 1.0 };
    if p.media_size == MediaSize::DefinedByDriver {
        return whole(scale);
    }
    vec![Sheet { page: i, w: pw, h: ph, scale, x: (pw - w * scale) / 2.0, y: (ph - h * scale) / 2.0 }]
}

/// The paper, upright; none where nothing asks for one, or it has no size.
fn paper(doc: &Document) -> Option<(f64, f64)> {
    let p = &doc.print_preferences;
    let (w, h) = match p.media_size {
        MediaSize::Letter => (612.0, 792.0),
        MediaSize::Legal => (612.0, 1008.0),
        MediaSize::Tabloid => (792.0, 1224.0),
        MediaSize::A3 => (842.0, 1191.0),
        MediaSize::A4 => (595.0, 842.0),
        MediaSize::A5 => (420.0, 595.0),
        MediaSize::DefinedByDriver if !matches!(p.scaling_mode, ScalingMode::FitToPage | ScalingMode::Tile) => return None,
        // No driver tells its paper, so the two fields say it.
        MediaSize::Custom | MediaSize::DefinedByDriver => (p.media_width, p.media_height),
    };
    (w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()).then_some((w, h))
}

// ── Which artboards ───────────────────────────────────────────

/// The artboards that `text` names, from 0, of `n`; all of them if it names none.
fn range(text: &str, n: usize) -> Vec<usize> {
    let mut named = vec![false; n];
    let bare: String = text.chars().filter(|c| !c.is_whitespace()).map(|c| if c == '\u{2013}' { '-' } else { c }).collect();
    let number = |t: &str| (!t.is_empty() && t.bytes().all(|b| b.is_ascii_digit())).then(|| t.parse::<usize>().unwrap_or(usize::MAX));
    for piece in bare.split(',') {
        let (from, to) = match piece.split_once('-') {
            None => match number(piece) { Some(k) => (k, k), None => continue },
            Some(("", "")) => continue,
            Some((a, "")) => match number(a) { Some(a) => (a, n.max(a)), None => continue },
            Some(("", b)) => match number(b) { Some(b) => (1, b.max(1)), None => continue },
            Some((a, b)) => match (number(a), number(b)) { (Some(a), Some(b)) => (a.min(b), a.max(b)), _ => continue },
        };
        for k in from.max(1)..=to.min(n) {
            named[k - 1] = true;
        }
    }
    let chosen: Vec<usize> = (0..n).filter(|k| named[*k]).collect();
    if chosen.is_empty() { (0..n).collect() } else { chosen }
}

fn chosen_artboards(doc: &Document) -> Vec<&Artboard> {
    let p = &doc.print_preferences;
    let all = doc.artboards.len();
    let chosen = if p.artboard_range_mode == ArtboardRangeMode::Range { range(&p.artboard_range, all) } else { (0..all).collect() };
    let chosen: Vec<&Artboard> = chosen.into_iter().map(|k| &doc.artboards[k]).collect();
    if !p.skip_blank_artboards {
        return chosen;
    }
    let boxes = printed_boxes(doc);
    let s = artwork_scale(doc);
    let covered = |ab: &Artboard| boxes.iter().any(|&(x, y, w, h)| {
        let (x, y) = (s * (x - ab.x) + p.placement_x, s * (y - ab.y) + p.placement_y);
        x.max(0.0) < (x + s * w).min(ab.width) && y.max(0.0) < (y + s * h).min(ab.height)
    });
    let full: Vec<&Artboard> = chosen.iter().copied().filter(|ab| covered(ab)).collect();
    if full.is_empty() { chosen.into_iter().take(1).collect() } else { full }
}

/// The boxes of what is printed, with the strokes.
fn printed_boxes(doc: &Document) -> Vec<(f64, f64, f64, f64)> {
    fn walk(doc: &Document, resolver: &crate::document::id_index::DocResolver, elem: &Element, path: &mut Vec<usize>, out: &mut Vec<(f64, f64, f64, f64)>) {
        if elem.visibility() == Visibility::Invisible {
            return;
        }
        if let (Element::Layer(_) | Element::Group(_), Some(children)) = (elem, elem.children()) {
            for (i, child) in children.iter().enumerate() {
                path.push(i);
                walk(doc, resolver, child, path, out);
                path.pop();
            }
        } else if let Some(b) = crate::document::evaluated_bounds::element_box_on_page(doc, path, resolver, Element::bounds) {
            out.push(b);
        }
    }
    let printed = as_printed(doc);
    let resolver = crate::document::id_index::DocResolver::new(&printed);
    let mut out = vec![];
    for (i, layer) in printed.layers.iter().enumerate() {
        walk(&printed, &resolver, layer, &mut vec![i], &mut out);
    }
    out
}

// ── Pages ───────────────────────────────────────────

/// One page as it is before the paper: the artboard with its bleed and the room for
/// its marks. The artboard sits inside at `trim_x_off`, `trim_y_off`, and the marks
/// stand about it.
#[derive(Debug, Clone)]
pub struct Page {
    pub w: f64,
    pub h: f64,
    /// PDF-space (y-up) offset from page origin to the artboard's
    /// bottom-left corner. Equal to ``bleed_left + mark_gutter`` /
    /// ``bleed_bottom + mark_gutter``.
    pub trim_x_off: f64,
    pub trim_y_off: f64,
    /// Source rect in document coordinates. Drawing transforms map
    /// (src_x, src_y) → (trim_x_off, trim_y_off + src_h) in PDF.
    pub src_x: f64,
    pub src_y: f64,
    pub src_w: f64,
    pub src_h: f64,
    /// PRINT.md §Phase 3: when ``Some(name)``, this page is one
    /// channel of a separations job, labelled with the ink name.
    /// The artwork is the same as in Composite mode.
    pub separation_label: Option<String>,
    /// The colour of its artboard; none for a page of them all.
    pub board: Option<ArtboardFill>,
}

/// Resolve the active bleed values per PRINT.md §Phase 2:
/// document-level bleed when ``use_document_bleed`` is true, else the
/// per-print overrides on ``MarksAndBleed``.
pub fn active_bleed(doc: &Document) -> (f64, f64, f64, f64) {
    let m = &doc.print_preferences.marks_and_bleed;
    if m.use_document_bleed {
        let s = &doc.document_setup;
        (s.bleed_top, s.bleed_right, s.bleed_bottom, s.bleed_left)
    } else {
        (m.bleed_top, m.bleed_right, m.bleed_bottom, m.bleed_left)
    }
}

/// Width of the gutter between the bleed edge and the page edge that
/// holds printer's marks. Zero when no mark category is enabled so
/// pages don't grow needlessly.
fn mark_gutter(m: &MarksAndBleed) -> f64 {
    let any = m.all_printer_marks
        || m.trim_marks
        || m.registration_marks
        || m.color_bars
        || m.page_information;
    if any {
        m.mark_offset + TRIM_MARK_LENGTH + 2.0
    } else {
        0.0
    }
}

pub fn pages(doc: &Document) -> Vec<Page> {
    let (bt, br, bb, bl) = active_bleed(doc);
    let g = mark_gutter(&doc.print_preferences.marks_and_bleed);
    let make_page = |src_x: f64, src_y: f64, src_w: f64, src_h: f64, board: Option<ArtboardFill>| Page {
        board,
        w: src_w + bl + br + 2.0 * g,
        h: src_h + bt + bb + 2.0 * g,
        trim_x_off: bl + g,
        trim_y_off: bb + g,
        src_x,
        src_y,
        src_w,
        src_h,
        separation_label: None,
    };
    let base: Vec<Page> = if doc.print_preferences.ignore_artboards || doc.artboards.is_empty() {
        let (x, y, w, h) = if doc.artboards.is_empty() {
            (0.0, 0.0, 612.0, 792.0)
        } else {
            artboard_bounds_union(&doc.artboards)
        };
        vec![make_page(x, y, w, h, None)]
    } else {
        chosen_artboards(doc)
            .into_iter()
            .map(|ab| make_page(ab.x, ab.y, ab.width, ab.height, Some(ab.fill.clone())))
            .collect()
    };
    expand_for_separations(doc, base)
}

/// In Composite mode, return ``base`` unchanged. In Separations mode,
/// emit one copy of every base page per enabled ink in
/// ``output.inks`` (artboard-major order: artboard 1 / Cyan, artboard
/// 1 / Magenta, …, artboard 2 / Cyan, …). When Separations mode is
/// chosen but no inks are enabled, return ``base`` so the user still
/// gets a PDF — silent fall-through is friendlier than an empty file.
fn expand_for_separations(doc: &Document, base: Vec<Page>) -> Vec<Page> {
    let out = &doc.print_preferences.output;
    if out.mode != OutputMode::Separations {
        return base;
    }
    let enabled: Vec<&str> = out.inks.iter()
        .filter(|i| i.print)
        .map(|i| i.name.as_str())
        .collect();
    if enabled.is_empty() {
        return base;
    }
    let mut expanded = Vec::with_capacity(base.len() * enabled.len());
    for page in base.into_iter() {
        for name in &enabled {
            let mut p = page.clone();
            p.separation_label = Some((*name).to_string());
            expanded.push(p);
        }
    }
    expanded
}

fn artboard_bounds_union(abs: &[Artboard]) -> (f64, f64, f64, f64) {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for ab in abs {
        min_x = min_x.min(ab.x);
        min_y = min_y.min(ab.y);
        max_x = max_x.max(ab.x + ab.width);
        max_y = max_y.max(ab.y + ab.height);
    }
    (min_x, min_y, max_x - min_x, max_y - min_y)
}

// ── What is printed ───────────────────────────────────────────

/// The document as it is printed: the layers the job asks for, and each thing
/// with its looks, as an outline is a way of seeing the screen (PRINT.md, What is
/// printed).
pub fn as_printed(doc: &Document) -> Document {
    let filter = &doc.print_preferences.print_layers;
    let all = |of: &[Element]| of.iter().map(|e| printed_element(e, filter)).collect();
    Document { layers: all(&doc.layers), symbols: all(&doc.symbols), ..doc.clone() }
}

fn printed_element(elem: &Element, filter: &PrintLayers) -> Element {
    let mut out = match elem {
        Element::Text(t) => Element::Text(readable(t)),
        _ => elem.clone(),
    };
    // A layer that is not for print stays away with all it holds.
    let off_paper = matches!((elem, filter), (Element::Layer(l), PrintLayers::VisiblePrintable) if !l.prints);
    let common = out.common_mut();
    if off_paper {
        common.visibility = Visibility::Invisible;
    }
    if common.visibility == Visibility::Outline
        || matches!((elem, filter), (Element::Layer(_), PrintLayers::All)) && common.visibility == Visibility::Invisible
    {
        common.visibility = Visibility::Preview;
    }
    if let Some(children) = out.children_mut() {
        for child in children.iter_mut() {
            *child = Rc::new(printed_element(child, filter));
        }
    }
    if let Element::Live(crate::geometry::live::LiveVariant::Transformed(t)) = &mut out {
        t.child = Rc::new(printed_element(&t.child, filter));
    }
    out
}

/// A text without the values that say nothing any reader can make out, which the
/// canvas draws as if they were not there.
fn readable(t: &TextElem) -> TextElem {
    let mut t = t.clone();
    let percent = |v: &str| v.is_empty() || v.trim().parse::<f64>().is_ok();
    let em = |v: &str| v.is_empty() || crate::geometry::tspan::parse_em_as_thousandths(v).is_some();
    for (v, reads) in [(&mut t.letter_spacing, em as fn(&str) -> bool), (&mut t.kerning, em),
                       (&mut t.horizontal_scale, percent), (&mut t.vertical_scale, percent), (&mut t.rotate, percent)] {
        if !reads(v) { v.clear(); }
    }
    if crate::algorithms::text_runs::baseline_shift(&t).is_none() { t.baseline_shift.clear(); }
    t
}

// ── Marks ─────────────────────────────────────────────────────

/// One thing of the marks, in the page's space, y up from its lower left corner.
#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    /// Black lines and circles (centre, radius), `width` wide.
    Lines { width: f64, lines: Vec<[f64; 4]>, circle: Option<(f64, f64, f64)> },
    /// A square from its lower left corner.
    Square { x: f64, y: f64, side: f64, rgb: [f64; 3] },
    /// Black Helvetica of 6 pt from the start of its baseline.
    Text { x: f64, y: f64, text: String },
}

/// The marks of a page (EXPORT.md, The marks), and the name of its ink.
pub fn marks(doc: &Document, page: &Page) -> Vec<Mark> {
    let m = &doc.print_preferences.marks_and_bleed;
    let (l, b, r, t) = (page.trim_x_off, page.trim_y_off, page.trim_x_off + page.src_w, page.trim_y_off + page.src_h);
    let o = m.mark_offset;
    let mut out = vec![];
    if m.all_printer_marks || m.trim_marks {
        let n = TRIM_MARK_LENGTH;
        let lines = [(l, -1.0), (r, 1.0)].into_iter().flat_map(|(x, sx)| [(b, -1.0), (t, 1.0)].into_iter().flat_map(move |(y, sy)| {
            [[x + sx * o, y, x + sx * (o + n), y], [x, y + sy * o, x, y + sy * (o + n)]]
        })).collect();
        out.push(Mark::Lines { width: m.trim_mark_weight.max(0.05), lines, circle: None });
    }
    if m.all_printer_marks || m.registration_marks {
        let off = o + REG_MARK_RADIUS;
        for (x, y) in [((l + r) / 2.0, t + off), ((l + r) / 2.0, b - off), (l - off, (b + t) / 2.0), (r + off, (b + t) / 2.0)] {
            let arm = REG_MARK_RADIUS + 2.0;
            out.push(Mark::Lines { width: 0.5, lines: vec![[x - arm, y, x + arm, y], [x, y - arm, x, y + arm]], circle: Some((x, y, REG_MARK_RADIUS)) });
        }
    }
    if m.all_printer_marks || m.color_bars {
        let inks = [[0.0, 1.0, 1.0], [1.0, 0.0, 1.0], [1.0, 1.0, 0.0], [0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.5; 3]];
        for (i, rgb) in inks.into_iter().enumerate() {
            out.push(Mark::Square { x: l + i as f64 * COLOR_BAR_SWATCH, y: t + o, side: COLOR_BAR_SWATCH, rgb });
        }
    }
    if m.all_printer_marks || m.page_information {
        out.push(Mark::Text { x: l, y: b - o - 8.0, text: "Jas \u{b1} page".into() });
    }
    if let Some(name) = &page.separation_label {
        // EXPORT.md: letters of the name beyond plain ASCII are dropped.
        let text = name.chars().filter(|c| (' '..='~').contains(c)).collect();
        out.push(Mark::Text { x: r - 80.0, y: b - 14.0, text });
    }
    out
}

// ── Scale ─────────────────────────────────────────────────────

/// The job's own scale of the artwork on its page.
pub fn artwork_scale(doc: &Document) -> f64 {
    match doc.print_preferences.scaling_mode {
        ScalingMode::DoNotScale | ScalingMode::FitToPage | ScalingMode::Tile => 1.0,
        ScalingMode::Custom => doc.print_preferences.custom_scale / 100.0,
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::op_apply::set_print_config_field;
    use serde_json::Value;

    /// The document of a case of `test_fixtures/print/sheets.json`.
    pub(crate) fn drawing(case: &Value) -> Document {
        let pair = |v: &Value| -> Vec<f64> { v.as_array().unwrap().iter().map(|n| n.as_f64().unwrap()).collect() };
        let mut doc = Document::default();
        doc.artboards = case["artboards"].as_array().unwrap().iter().enumerate().map(|(i, b)| {
            let b = pair(b);
            Artboard { x: b[0], y: b[1], width: b[2], height: b[3], ..Artboard::default_with_id(format!("a{i}")) }
        }).collect();
        let rects = |key: &str, visibility: Visibility| -> Vec<Rc<Element>> {
            case[key].as_array().into_iter().flatten().map(|r| {
                let r = pair(r);
                let mut e = Element::Rect(RectElem { x: r[0], y: r[1], width: r[2], height: r[3], rx: 0.0, ry: 0.0,
                    fill: Some(Fill::new(Color::BLACK)), stroke: None, common: CommonProps::default(), fill_gradient: None, stroke_gradient: None });
                e.common_mut().visibility = visibility;
                Rc::new(e)
            }).collect()
        };
        let shown = Element::Group(GroupElem { children: rects("hidden", Visibility::Invisible), ..Default::default() });
        doc.layers = vec![Element::Layer(LayerElem { children: [rects("rects", Visibility::Preview), vec![Rc::new(shown)]].concat(), ..Default::default() })];
        for (key, value) in case["prefs"].as_object().unwrap() {
            let (verb, field, index) = match key.split_once('_') {
                Some(("mab", f)) => ("set_marks_and_bleed_field", f, 0),
                Some(("out", f)) => match f.strip_prefix("ink") {
                    Some(f) => ("set_output_ink_field", &f[2..], f[..1].parse().unwrap()),
                    None => ("set_output_field", f, 0),
                },
                _ => ("set_print_preferences_field", key.as_str(), 0),
            };
            assert!(set_print_config_field(&mut doc, verb, field, value, index), "{key}");
        }
        doc
    }

    /// EXPORT.md, The marks: of an ink's name only plain letters stand there.
    #[test]
    fn an_inks_name_loses_what_is_not_plain() {
        let mut doc = Document::default();
        doc.print_preferences.output.mode = OutputMode::Separations;
        doc.print_preferences.output.inks[0].name = "Bl\u{e4}u \u{b1}5 (x)".into();
        let page = pages(&doc).remove(0);
        assert_eq!(marks(&doc, &page), [Mark::Text { x: page.w - 80.0, y: -14.0, text: "Blu 5 (x)".into() }]);
    }

    /// EXPORT.md, The pages. The cases are shared with the Mac, and so is the way
    /// they are read: the sheets as they are worked out, and the PDF's own pages.
    #[test]
    fn a_job_prints_on_these_sheets() {
        let raw = include_str!(concat!("../../../test_fixtures/", "print/sheets.json"));
        let root: Value = serde_json::from_str(raw).unwrap();
        let cases = root["cases"].as_array().unwrap();
        assert!(cases.len() >= 50);
        let near = |a: f64, b: &Value| (a - b.as_f64().unwrap()).abs() < 1e-6;
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let doc = drawing(case);
            let pages = pages(&doc);
            let got = sheets(&doc, &pages);
            let want = case["sheets"].as_array().unwrap();
            assert_eq!(got.len(), want.len(), "{name}: {got:?}");
            for (i, (sheet, want)) in got.iter().zip(want).enumerate() {
                let page = &pages[sheet.page];
                let board = doc.artboards.iter().position(|a| page.board.is_some() && a.x == page.src_x).map_or(0, |k| k + 1);
                assert_eq!(board as u64, want["artboard"].as_u64().unwrap(), "{name}, sheet {i}: its artboard");
                assert_eq!(page.separation_label.as_deref(), want["ink"].as_str(), "{name}, sheet {i}: its ink");
                assert!(near(sheet.w, &want["size"][0]) && near(sheet.h, &want["size"][1]) && near(sheet.scale, &want["scale"])
                    && near(sheet.x, &want["at"][0]) && near(sheet.y, &want["at"][1]), "{name}, sheet {i}: {sheet:?}, not {want}");
            }
            let pdf = crate::geometry::pdf::document_to_pdf(&doc);
            let text = String::from_utf8_lossy(&pdf);
            let boxes: Vec<Vec<f64>> = text.split("/MediaBox [").skip(1)
                .map(|t| t[..t.find(']').unwrap()].split(' ').skip(2).map(|n| n.parse().unwrap()).collect()).collect();
            assert_eq!(boxes, got.iter().map(|s| vec![s.w, s.h]).collect::<Vec<_>>(), "{name}: the PDF's pages");
        }
    }
}
