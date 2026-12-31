//! The exported PDF (transcripts/PRINT.md, What is printed): the pages, their
//! marks, and the file they are in. The artwork on a page is drawn by the walk
//! that draws the canvas, with a painter that writes PDF (`pdf_painter`).
//!
//! Written by hand, to keep the web build light: PDF 1.4, which has everything
//! the canvas does.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use crate::document::artboard::{Artboard, ArtboardFill};
use crate::document::document::Document;
use crate::document::print_preferences::{
    FontDownload, MarksAndBleed, OutputMode, PrintLayers, MediaSize, Orientation, ScalingMode,
};
use crate::geometry::element::*;
pub use crate::geometry::pdf_letters::{Faces, Pictures, PrintedFace, RasterRun, RunPicture};
use crate::geometry::pdf_letters::Letters;
use crate::geometry::pdf_painter::PdfPainter;
use crate::painter::{Brush, Painter, Rect};

/// Length of a single trim mark in points. Standard print convention.
const TRIM_MARK_LENGTH: f64 = 12.0;
/// Radius of the registration mark circle (with cross inscribed).
const REG_MARK_RADIUS: f64 = 4.0;
/// Edge of one color-bar swatch in points.
const COLOR_BAR_SWATCH: f64 = 10.0;

/// The file name a Print saves the document's PDF under: the document's name
/// with `.svg`, `.pdf` or `.jas` replaced by `.pdf`, or `Untitled.pdf`. The
/// web's download and the engine's `export_pdf` reply both use it.
pub fn pdf_filename_for(filename: &str) -> String {
    let trimmed = filename.trim();
    if trimmed.is_empty() {
        return "Untitled.pdf".to_string();
    }
    for ext in [".svg", ".pdf", ".jas"] {
        if let Some(stem) = trimmed.strip_suffix(ext) {
            return format!("{}.pdf", stem);
        }
    }
    format!("{}.pdf", trimmed)
}

/// The document as a PDF, its letters in the platform's faces: Windows has them to
/// give, and for a letter a font has not the face its drawing takes, so the letters
/// are read first, as the browser reads them first to ask for its faces
/// (`workspace::local_fonts`).
pub fn document_to_pdf(doc: &Document) -> Vec<u8> {
    #[cfg(all(feature = "d2d", windows))]
    let faces: Faces = {
        let asked = letters_printed(doc);
        Rc::new(move |font| crate::painter::direct2d::text::printed_faces_of(font, asked.get(font).unwrap_or(&BTreeSet::new())))
    };
    #[cfg(not(all(feature = "d2d", windows)))]
    let faces: Faces = Rc::new(|_| vec![]);
    document_to_pdf_in(doc, &faces)
}

/// What a page is printed in: each font of the drawing, with the letters it draws.
pub fn letters_printed(doc: &Document) -> BTreeMap<String, BTreeSet<char>> {
    let mut b = PdfBuilder::new();
    write_document(&mut b, doc);
    b.letters.asked
}

/// The document as a PDF: catalog, pages, page objects, content streams, the fonts,
/// xref, trailer. On the web, runs a page cannot hold as letters (complex scripts,
/// colour emoji) are drawn on a 288-dpi canvas and overlaid with invisible searchable text.
pub fn document_to_pdf_in(doc: &Document, faces: &Faces) -> Vec<u8> {
    #[cfg(all(target_arch = "wasm32", feature = "web"))]
    let pictures = web_sys::window().map(|_| crate::geometry::pdf_letters::canvas_pictures());
    #[cfg(not(all(target_arch = "wasm32", feature = "web")))]
    let pictures = None;
    document_to_pdf_with(doc, faces, pictures)
}

/// Like [`document_to_pdf_in`], with an explicit rasterizer for runs the page cannot
/// hold as letters (used on the web with the 288-dpi browser canvas and in host tests).
pub fn document_to_pdf_with(doc: &Document, faces: &Faces, pictures: Option<Pictures>) -> Vec<u8> {
    let mut b = PdfBuilder::new();
    match doc.print_preferences.graphics.font_download {
        FontDownload::None => {}
        FontDownload::Subset => b.letters.faces = Some(faces.clone()),
        FontDownload::Complete => (b.letters.faces, b.letters.whole) = (Some(faces.clone()), true),
    }
    b.letters.pictures = pictures;
    write_document(&mut b, doc);
    b.into_bytes()
}

fn write_document(b: &mut PdfBuilder, doc: &Document) {
    let pages = collect_pages(doc);
    let printed = as_printed(doc);
    let page_obj_ids = b.reserve_page_objs(pages.len());
    let pages_obj_id = b.next_id();
    let catalog_obj_id = b.next_id();

    b.write_header();

    let mut page_refs: Vec<usize> = Vec::with_capacity(pages.len());
    for (i, page) in pages.iter().enumerate() {
        let page_id = page_obj_ids[i];
        let (content, resources) = build_page(b, &printed, page);
        let content_id = b.write_stream("", &content);
        let f = fit(doc, page);
        b.write_page_obj(page_id, pages_obj_id, &page.media_box.map(|n| n * f), content_id, &resources);
        page_refs.push(page_id);
    }

    b.write_fonts();
    b.write_pages_obj(pages_obj_id, &page_refs);
    b.write_catalog_obj(catalog_obj_id, pages_obj_id);
    b.write_xref_and_trailer(catalog_obj_id);
}

// ── Page collection ───────────────────────────────────────────

/// Page descriptor. Phase 2: ``media_box`` is extended by the active
/// bleed plus mark gutter; the artwork's trim rect sits inside at
/// ``(trim_x_off, trim_y_off)`` and the mark renderer reads
/// trim_x_off / trim_y_off / trim_w / trim_h to position trim marks,
/// registration marks, color bars, and page information OUTSIDE the
/// trim rect.
#[derive(Debug, Clone)]
struct Page {
    media_box: [f64; 4], // [llx, lly, urx, ury] in points
    /// PDF-space (y-up) offset from page origin to the artboard's
    /// bottom-left corner. Equal to ``bleed_left + mark_gutter`` /
    /// ``bleed_bottom + mark_gutter``.
    trim_x_off: f64,
    trim_y_off: f64,
    /// Source rect in document coordinates. Drawing transforms map
    /// (src_x, src_y) → (trim_x_off, trim_y_off + src_h) in PDF.
    src_x: f64,
    src_y: f64,
    src_w: f64,
    src_h: f64,
    /// PRINT.md §Phase 3: when ``Some(name)``, this page is one
    /// channel of a separations job, labelled with the ink name.
    /// Phase 3 v1 renders the artwork the same way Composite mode
    /// does and stamps the label as a small page-info string;
    /// per-ink channel extraction is a deferred follow-up.
    separation_label: Option<String>,
    /// The colour of its artboard; none for a page of them all.
    board: Option<ArtboardFill>,
}

/// Resolve the active bleed values per PRINT.md §Phase 2:
/// document-level bleed when ``use_document_bleed`` is true, else the
/// per-print overrides on ``MarksAndBleed``.
fn active_bleed(doc: &Document) -> (f64, f64, f64, f64) {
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

fn collect_pages(doc: &Document) -> Vec<Page> {
    let (bt, br, bb, bl) = active_bleed(doc);
    let g = mark_gutter(&doc.print_preferences.marks_and_bleed);
    let make_page = |src_x: f64, src_y: f64, src_w: f64, src_h: f64, board: Option<ArtboardFill>| Page {
        board,
        media_box: [0.0, 0.0, src_w + bl + br + 2.0 * g, src_h + bt + bb + 2.0 * g],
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
        doc.artboards
            .iter()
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
fn as_printed(doc: &Document) -> Document {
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

/// One page: what it draws, and the resources it names.
fn build_page(b: &mut PdfBuilder, doc: &Document, page: &Page) -> (String, String) {
    let [_, _, w, h] = page.media_box;
    let label = b.font("Helvetica");
    let f = fit(doc, page);
    let mut p = PdfPainter::new(b, Rect { x: 0.0, y: 0.0, w: w * f, h: h * f });
    if f != 1.0 {
        p.push_state(Transform::scale(f, f));
    }
    let mut s = String::new();
    let (sx, sy) = scaling_pair(doc);
    let (px, py) = placement_pair(doc);

    // Phase 4: path-flattening tolerance. Default 1.0 matches PDF's
    // built-in default, so emit only when non-default to keep the
    // content stream byte-equivalent for unchanged docs. Clamp to
    // [0, 100] per PDF 1.7 §8.4.3.
    let flatness = doc.print_preferences.graphics.flatness;
    if (flatness - 1.0).abs() > f64::EPSILON {
        let clamped = flatness.clamp(0.0, 100.0);
        push_num(&mut s, clamped);
        s.push_str("i\n");
    }

    // Phase 5: rendering intent. PDF's ``ri`` operator takes the
    // intent's CamelCase name as a /Name object. Default
    // RelativeColorimetric matches PDF 1.7 §11.6.5.8 default;
    // emit only when non-default to keep unchanged docs
    // byte-equivalent.
    use crate::document::print_preferences::RenderingIntent;
    let intent = &doc.print_preferences.color_management.rendering_intent;
    if *intent != RenderingIntent::RelativeColorimetric {
        let name = match intent {
            RenderingIntent::Perceptual => "Perceptual",
            RenderingIntent::RelativeColorimetric => "RelativeColorimetric",
            RenderingIntent::Saturation => "Saturation",
            RenderingIntent::AbsoluteColorimetric => "AbsoluteColorimetric",
        };
        s.push_str("/");
        s.push_str(name);
        s.push_str(" ri\n");
    }

    p.write(&s);
    // The artwork, on its ground, as far as the bleed: the marks are beyond it.
    let (bt, br, bb, bl) = active_bleed(doc);
    let paper = Rect { x: page.trim_x_off - bl, y: page.trim_y_off - bb, w: page.src_w + bl + br, h: page.src_h + bt + bb };
    p.push_state(Transform::IDENTITY);
    if paper.w < w || paper.h < h {
        p.clip(&rect_path(&paper), FillRule::NonZero);
    }
    let ground = p.written();
    // From the drawing, y down, to the page, y up; the artboard's corner, the
    // job's own scale and offset.
    p.push_state(Transform { a: sx, b: 0.0, c: 0.0, d: -sy,
        e: page.trim_x_off + px - sx * page.src_x, f: page.trim_y_off + page.src_h - py + sy * page.src_y });
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
        crate::document::paint::emit_document(&mut p, doc);
    });
    p.pop_state();
    p.pop_state();
    let blended = p.blended;
    let mut under = String::new();
    // An artboard's colour is printed. Its white is the paper, which is drawn only
    // where something is blended with it: a page starts empty.
    let boards: Vec<(Rect, &ArtboardFill)> = match &page.board {
        Some(fill) => vec![(paper, fill)],
        None => doc.artboards.iter().map(|ab| (Rect {
            x: page.trim_x_off + ab.x - page.src_x, y: page.trim_y_off + page.src_h - (ab.y - page.src_y) - ab.height, w: ab.width, h: ab.height,
        }, &ab.fill)).collect(),
    };
    if blended {
        push_ground(&mut under, &paper, &Color::WHITE);
    }
    for (rect, fill) in boards {
        if let Some(c) = match fill { ArtboardFill::Color(hex) => Color::from_hex(hex), ArtboardFill::Transparent => None } {
            push_ground(&mut under, &rect, &c);
        }
    }
    p.write_at(ground, &under);

    // The marks, in the page's own space.
    let mut s = String::new();
    let face = p.font_name(label);
    emit_marks(&mut s, doc, page, &face);
    // Separations label (PRINT.md §Phase 3): the ink's name, so that the channels
    // can be told apart, above the bottom right corner, clear of the page's info
    // at the bottom left.
    if let Some(name) = &page.separation_label {
        emit_separation_label(&mut s, page, name, &face);
    }
    p.write(&s);
    if f != 1.0 {
        p.pop_state();
    }
    p.finish()
}

fn push_ground(out: &mut String, r: &Rect, c: &Color) {
    let (red, green, blue, _) = c.to_rgba();
    for n in [red, green, blue] { push_num(out, n); }
    out.push_str("rg\n");
    for n in [r.x, r.y, r.w, r.h] { push_num(out, n); }
    out.push_str("re\nf\n");
}

fn rect_path(r: &Rect) -> [PathCommand; 5] {
    let line = |x, y| PathCommand::LineTo { x, y };
    [PathCommand::MoveTo { x: r.x, y: r.y }, line(r.x + r.w, r.y), line(r.x + r.w, r.y + r.h), line(r.x, r.y + r.h), PathCommand::ClosePath]
}

/// Stamp the ink name in 6pt Helvetica at the bottom-right of the
/// trim rect. PDF strings are escaped so non-ASCII / special chars
/// don't corrupt the content stream.
fn emit_separation_label(s: &mut String, page: &Page, name: &str, face: &str) {
    let label_x = page.trim_x_off + page.src_w - 80.0;
    let label_y = page.trim_y_off - 14.0;
    s.push_str(&format!("q\nBT\n/{face} 6 Tf\n0 0 0 rg\n"));
    push_num(s, label_x);
    push_num(s, label_y);
    s.push_str("Td\n(");
    s.push_str(&pdf_escape_string(name));
    s.push_str(") Tj\nET\nQ\n");
}

/// Escape a string for inclusion in a PDF literal-string (between
/// parentheses): escape ``\`` ``(`` ``)`` per PDF 1.7 §7.3.4.2, and
/// drop any non-printable byte to avoid breaking the content stream.
fn pdf_escape_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            c if (c as u32) >= 0x20 && (c as u32) < 0x7f => out.push(c),
            _ => {} // skip non-ASCII; PDF default font has no glyph anyway
        }
    }
    out
}

/// Draw the printer's marks around the page's trim rect (PRINT.md
/// §Phase 2). Operates in page (PDF y-up) space. Order: trim marks,
/// registration marks, color bars, page information.
fn emit_marks(s: &mut String, doc: &Document, page: &Page, face: &str) {
    let m = &doc.print_preferences.marks_and_bleed;
    let any = m.all_printer_marks
        || m.trim_marks
        || m.registration_marks
        || m.color_bars
        || m.page_information;
    if !any {
        return;
    }
    let trim_x = page.trim_x_off;
    let trim_y = page.trim_y_off;
    let trim_w = page.src_w;
    let trim_h = page.src_h;
    if m.all_printer_marks || m.trim_marks {
        emit_trim_marks(s, trim_x, trim_y, trim_w, trim_h, m.mark_offset, m.trim_mark_weight);
    }
    if m.all_printer_marks || m.registration_marks {
        emit_registration_marks(s, trim_x, trim_y, trim_w, trim_h, m.mark_offset);
    }
    if m.all_printer_marks || m.color_bars {
        emit_color_bars(s, trim_x, trim_y, trim_w, trim_h, m.mark_offset);
    }
    if m.all_printer_marks || m.page_information {
        emit_page_info(s, trim_x, trim_y, trim_w, m.mark_offset, face);
    }
}

/// Eight short black lines, two at each corner of the trim rect,
/// offset by ``mark_offset`` and of ``TRIM_MARK_LENGTH``.
fn emit_trim_marks(s: &mut String, tx: f64, ty: f64, tw: f64, th: f64,
                   mark_offset: f64, weight: f64) {
    s.push_str("q\n0 0 0 RG\n");
    push_num(s, weight.max(0.05));
    s.push_str("w\n");
    let l = TRIM_MARK_LENGTH;
    let g = mark_offset;
    // For each corner, draw one horizontal and one vertical mark.
    // Bottom-left corner.
    push_line(s, tx - g - l, ty,         tx - g,       ty);
    push_line(s, tx,         ty - g - l, tx,           ty - g);
    // Bottom-right.
    push_line(s, tx + tw + g, ty,         tx + tw + g + l, ty);
    push_line(s, tx + tw,     ty - g - l, tx + tw,         ty - g);
    // Top-left.
    push_line(s, tx - g - l, ty + th,         tx - g,    ty + th);
    push_line(s, tx,         ty + th + g,     tx,        ty + th + g + l);
    // Top-right.
    push_line(s, tx + tw + g, ty + th,         tx + tw + g + l, ty + th);
    push_line(s, tx + tw,     ty + th + g,     tx + tw,         ty + th + g + l);
    s.push_str("Q\n");
}

/// Four registration marks (cross-in-circle) at the midpoints of the
/// trim rect's edges, offset outward by ``mark_offset``.
fn emit_registration_marks(s: &mut String, tx: f64, ty: f64, tw: f64, th: f64,
                            mark_offset: f64) {
    s.push_str("q\n0 0 0 RG\n0.5 w\n");
    let r = REG_MARK_RADIUS;
    let off = mark_offset + r;
    let cx_top = tx + tw / 2.0;
    let cy_top = ty + th + off;
    emit_reg_mark(s, cx_top, cy_top, r);
    let cx_bot = tx + tw / 2.0;
    let cy_bot = ty - off;
    emit_reg_mark(s, cx_bot, cy_bot, r);
    let cx_lft = tx - off;
    let cy_lft = ty + th / 2.0;
    emit_reg_mark(s, cx_lft, cy_lft, r);
    let cx_rgt = tx + tw + off;
    let cy_rgt = ty + th / 2.0;
    emit_reg_mark(s, cx_rgt, cy_rgt, r);
    s.push_str("Q\n");
}

fn emit_reg_mark(s: &mut String, cx: f64, cy: f64, r: f64) {
    // Circle.
    emit_circle(s, cx, cy, r, r);
    s.push_str("S\n");
    // Cross extending slightly past the circle for visibility.
    let arm = r + 2.0;
    push_line(s, cx - arm, cy, cx + arm, cy);
    push_line(s, cx, cy - arm, cx, cy + arm);
}

/// Eight-square color bar above the trim rect's top edge: the
/// process colors C/M/Y/K plus their RGB complements R/G/B and a
/// 50%-grey reference.
fn emit_color_bars(s: &mut String, tx: f64, ty: f64, tw: f64, th: f64,
                   mark_offset: f64) {
    let _ = tw;
    let swatches: [(f64, f64, f64); 8] = [
        (0.0, 1.0, 1.0), // C
        (1.0, 0.0, 1.0), // M
        (1.0, 1.0, 0.0), // Y
        (0.0, 0.0, 0.0), // K
        (1.0, 0.0, 0.0), // R
        (0.0, 1.0, 0.0), // G
        (0.0, 0.0, 1.0), // B
        (0.5, 0.5, 0.5), // grey
    ];
    let bar_x = tx;
    let bar_y = ty + th + mark_offset;
    s.push_str("q\n");
    for (i, (r, g, b)) in swatches.iter().enumerate() {
        push_num(s, *r);
        push_num(s, *g);
        push_num(s, *b);
        s.push_str("rg\n");
        push_num(s, bar_x + (i as f64) * COLOR_BAR_SWATCH);
        push_num(s, bar_y);
        push_num(s, COLOR_BAR_SWATCH);
        push_num(s, COLOR_BAR_SWATCH);
        s.push_str("re\nf\n");
    }
    s.push_str("Q\n");
}

/// Single-line page info text along the bottom mark gutter. Phase 2
/// emits "Jas — page" placeholder text using Helvetica 6pt; later
/// phases will substitute filename / artboard name / date.
fn emit_page_info(s: &mut String, tx: f64, ty: f64, tw: f64, mark_offset: f64, face: &str) {
    let _ = tw;
    let info_y = ty - mark_offset - 8.0;
    s.push_str(&format!("q\nBT\n/{face} 6 Tf\n0 0 0 rg\n"));
    push_num(s, tx);
    push_num(s, info_y);
    s.push_str("Td\n(Jas \\261 page) Tj\nET\nQ\n");
}

fn push_line(s: &mut String, x1: f64, y1: f64, x2: f64, y2: f64) {
    push_num(s, x1);
    push_num(s, y1);
    s.push_str("m\n");
    push_num(s, x2);
    push_num(s, y2);
    s.push_str("l\nS\n");
}

/// How much smaller the whole page is printed, bleed and marks with it, so that
/// it fits on the paper (EXPORT.md, Scale and place): 1 unless `scaling_mode` is
/// `fit_to_page` and the page is larger than the paper.
fn fit(doc: &Document, page: &Page) -> f64 {
    let p = &doc.print_preferences;
    if p.scaling_mode != ScalingMode::FitToPage {
        return 1.0;
    }
    let (short, long) = match p.media_size {
        MediaSize::Letter => (612.0, 792.0),
        MediaSize::Legal => (612.0, 1008.0),
        MediaSize::Tabloid => (792.0, 1224.0),
        MediaSize::A3 => (842.0, 1191.0),
        MediaSize::A4 => (595.0, 842.0),
        MediaSize::A5 => (420.0, 595.0),
        // No driver tells its paper, so the two fields say it.
        MediaSize::Custom | MediaSize::DefinedByDriver => (p.media_width, p.media_height),
    };
    let upright = (short / page.media_box[2]).min(long / page.media_box[3]);
    let turned = (long / page.media_box[2]).min(short / page.media_box[3]);
    let f = match p.orientation {
        _ if p.auto_rotate => upright.max(turned),
        Orientation::Portrait => upright,
        Orientation::Landscape => turned,
    };
    // A paper of no size is none.
    if f > 0.0 { f.min(1.0) } else { 1.0 }
}

fn scaling_pair(doc: &Document) -> (f64, f64) {
    match doc.print_preferences.scaling_mode {
        ScalingMode::DoNotScale | ScalingMode::FitToPage => (1.0, 1.0),
        ScalingMode::Custom => {
            let s = doc.print_preferences.custom_scale / 100.0;
            (s, s)
        }
    }
}

fn placement_pair(doc: &Document) -> (f64, f64) {
    (
        doc.print_preferences.placement_x,
        doc.print_preferences.placement_y,
    )
}

// ── Operators ─────────────────────────────────────────────────

pub(super) fn push_path(out: &mut String, commands: &[PathCommand]) {
    // Track current point so SmoothCurveTo / SmoothQuadTo can compute
    // the reflected control point; track previous control point for
    // the smooth variants per SVG 1.1 §8.3.6.
    let mut cur: (f64, f64) = (0.0, 0.0);
    let mut prev_cubic_cp: Option<(f64, f64)> = None;
    let mut prev_quad_cp: Option<(f64, f64)> = None;

    for cmd in commands {
        match cmd {
            PathCommand::MoveTo { x, y } => {
                push_num(out, *x);
                push_num(out, *y);
                out.push_str("m\n");
                cur = (*x, *y);
                prev_cubic_cp = None;
                prev_quad_cp = None;
            }
            PathCommand::LineTo { x, y } => {
                push_num(out, *x);
                push_num(out, *y);
                out.push_str("l\n");
                cur = (*x, *y);
                prev_cubic_cp = None;
                prev_quad_cp = None;
            }
            PathCommand::CurveTo { x1, y1, x2, y2, x, y } => {
                push_num(out, *x1);
                push_num(out, *y1);
                push_num(out, *x2);
                push_num(out, *y2);
                push_num(out, *x);
                push_num(out, *y);
                out.push_str("c\n");
                cur = (*x, *y);
                prev_cubic_cp = Some((*x2, *y2));
                prev_quad_cp = None;
            }
            PathCommand::SmoothCurveTo { x2, y2, x, y } => {
                let (x1, y1) = match prev_cubic_cp {
                    Some((px, py)) => (2.0 * cur.0 - px, 2.0 * cur.1 - py),
                    None => cur,
                };
                push_num(out, x1);
                push_num(out, y1);
                push_num(out, *x2);
                push_num(out, *y2);
                push_num(out, *x);
                push_num(out, *y);
                out.push_str("c\n");
                cur = (*x, *y);
                prev_cubic_cp = Some((*x2, *y2));
                prev_quad_cp = None;
            }
            PathCommand::QuadTo { x1, y1, x, y } => {
                // Convert quad → cubic so we don't depend on PDF's
                // 'v' operator reading "current point" reliably across
                // viewers.
                let (cp1, cp2) = quad_to_cubic_cps(cur, (*x1, *y1), (*x, *y));
                push_num(out, cp1.0);
                push_num(out, cp1.1);
                push_num(out, cp2.0);
                push_num(out, cp2.1);
                push_num(out, *x);
                push_num(out, *y);
                out.push_str("c\n");
                cur = (*x, *y);
                prev_cubic_cp = None;
                prev_quad_cp = Some((*x1, *y1));
            }
            PathCommand::SmoothQuadTo { x, y } => {
                let q_ctrl = match prev_quad_cp {
                    Some((px, py)) => (2.0 * cur.0 - px, 2.0 * cur.1 - py),
                    None => cur,
                };
                let (cp1, cp2) = quad_to_cubic_cps(cur, q_ctrl, (*x, *y));
                push_num(out, cp1.0);
                push_num(out, cp1.1);
                push_num(out, cp2.0);
                push_num(out, cp2.1);
                push_num(out, *x);
                push_num(out, *y);
                out.push_str("c\n");
                cur = (*x, *y);
                prev_cubic_cp = None;
                prev_quad_cp = Some(q_ctrl);
            }
            PathCommand::ArcTo { x, y, .. } => {
                // A straight line to the end. No opened document holds
                // an arc: the readers write each out as curves
                // (`path_ops::plain_segments`).
                push_num(out, *x);
                push_num(out, *y);
                out.push_str("l\n");
                cur = (*x, *y);
                prev_cubic_cp = None;
                prev_quad_cp = None;
            }
            PathCommand::ClosePath => {
                out.push_str("h\n");
                prev_cubic_cp = None;
                prev_quad_cp = None;
            }
        }
    }
}

fn quad_to_cubic_cps(
    p0: (f64, f64),
    pc: (f64, f64),
    p1: (f64, f64),
) -> ((f64, f64), (f64, f64)) {
    // Standard quad → cubic conversion: cp1 = p0 + 2/3 (pc - p0),
    // cp2 = p1 + 2/3 (pc - p1).
    let cp1 = (
        p0.0 + 2.0 / 3.0 * (pc.0 - p0.0),
        p0.1 + 2.0 / 3.0 * (pc.1 - p0.1),
    );
    let cp2 = (
        p1.0 + 2.0 / 3.0 * (pc.0 - p1.0),
        p1.1 + 2.0 / 3.0 * (pc.1 - p1.1),
    );
    (cp1, cp2)
}

/// Approximate a circle/ellipse with four cubic Beziers using the
/// classic 0.5522847498 magic constant.
fn emit_circle(out: &mut String, cx: f64, cy: f64, rx: f64, ry: f64) {
    const K: f64 = 0.5522847498307933;
    let cox = rx * K;
    let coy = ry * K;
    push_num(out, cx + rx);
    push_num(out, cy);
    out.push_str("m\n");
    push_num(out, cx + rx);
    push_num(out, cy + coy);
    push_num(out, cx + cox);
    push_num(out, cy + ry);
    push_num(out, cx);
    push_num(out, cy + ry);
    out.push_str("c\n");
    push_num(out, cx - cox);
    push_num(out, cy + ry);
    push_num(out, cx - rx);
    push_num(out, cy + coy);
    push_num(out, cx - rx);
    push_num(out, cy);
    out.push_str("c\n");
    push_num(out, cx - rx);
    push_num(out, cy - coy);
    push_num(out, cx - cox);
    push_num(out, cy - ry);
    push_num(out, cx);
    push_num(out, cy - ry);
    out.push_str("c\n");
    push_num(out, cx + cox);
    push_num(out, cy - ry);
    push_num(out, cx + rx);
    push_num(out, cy - coy);
    push_num(out, cx + rx);
    push_num(out, cy);
    out.push_str("c\n");
    out.push_str("h\n");
}

pub(super) fn push_num(s: &mut String, n: f64) {
    let v = if n.is_finite() { n } else { 0.0 };
    let rounded = (v * 10000.0).round() / 10000.0;
    if rounded == rounded.trunc() {
        s.push_str(&format!("{:.0} ", rounded));
    } else {
        let f = format!("{:.4}", rounded);
        let f = f.trim_end_matches('0').trim_end_matches('.');
        s.push_str(f);
        s.push(' ');
    }
}

// ── PDF object table builder ──────────────────────────────────

pub(super) struct PdfBuilder {
    bytes: Vec<u8>,
    /// `offsets[id - 1]` = byte offset of obj `id`. Reserved IDs
    /// have `None` until written.
    offsets: Vec<Option<usize>>,
    next: usize, // next free obj id
    /// The dictionaries written, by what they say: one is enough of each.
    written: HashMap<String, usize>,
    pub(super) letters: Letters,
}

impl PdfBuilder {
    pub(super) fn new() -> Self {
        Self {
            bytes: Vec::new(),
            offsets: Vec::new(),
            next: 1,
            written: HashMap::new(),
            letters: Letters::default(),
        }
    }

    pub(super) fn next_id(&mut self) -> usize {
        let id = self.next;
        self.next += 1;
        self.offsets.push(None);
        id
    }

    fn reserve_page_objs(&mut self, n: usize) -> Vec<usize> {
        (0..n).map(|_| self.next_id()).collect()
    }

    fn write_header(&mut self) {
        // Binary marker per PDF 32000-1 §7.5.2.
        self.bytes
            .extend_from_slice(b"%PDF-1.4\n%\xC1\xC2\xC3\xC4\n");
    }

    fn record_offset(&mut self, id: usize) {
        let pos = self.bytes.len();
        self.offsets[id - 1] = Some(pos);
    }

    /// Write a stream whose dictionary begins with `dict`, as an object.
    pub(super) fn write_stream(&mut self, dict: &str, content: &str) -> usize {
        self.write_bytes(dict, content.as_bytes())
    }

    /// Write a stream as [`PdfBuilder::write_stream`] does, packed.
    pub(super) fn write_packed(&mut self, dict: &str, content: &[u8]) -> usize {
        use std::io::Write;
        let mut packs = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        let packed = packs.write_all(content).and_then(|()| packs.finish()).expect("memory takes what is written");
        self.write_bytes(&format!("{dict} /Filter /FlateDecode"), &packed)
    }

    fn write_bytes(&mut self, dict: &str, content: &[u8]) -> usize {
        let id = self.next_id();
        self.record_offset(id);
        self.bytes.extend_from_slice(format!("{id} 0 obj\n<< {dict} /Length {} >>\nstream\n", content.len()).as_bytes());
        self.bytes.extend_from_slice(content);
        self.bytes.extend_from_slice(b"\nendstream\nendobj\n");
        id
    }

    /// Write a dictionary as an object, or find the one that says the same.
    pub(super) fn write_dict(&mut self, dict: &str) -> usize {
        if let Some(id) = self.written.get(dict) { return *id; }
        let id = self.next_id();
        self.write_dict_as(id, dict);
        self.written.insert(dict.to_string(), id);
        id
    }

    /// Write a dictionary as the object kept for it.
    pub(super) fn write_dict_as(&mut self, id: usize, dict: &str) {
        self.record_offset(id);
        self.bytes.extend_from_slice(format!("{id} 0 obj\n{dict}\nendobj\n").as_bytes());
    }

    /// One of the faces every reader has.
    pub(super) fn font(&mut self, face: &str) -> usize {
        self.write_dict(&format!("<< /Type /Font /Subtype /Type1 /BaseFont /{face} /Encoding /WinAnsiEncoding >>"))
    }

    fn write_page_obj(
        &mut self,
        id: usize,
        parent: usize,
        media_box: &[f64; 4],
        contents: usize,
        resources: &str,
    ) {
        self.record_offset(id);
        let body = format!(
            "{} 0 obj\n<< /Type /Page /Parent {} 0 R /MediaBox [{} {} {} {}] /Contents {} 0 R /Resources {resources} >>\nendobj\n",
            id, parent,
            fmt_pdf_num(media_box[0]), fmt_pdf_num(media_box[1]),
            fmt_pdf_num(media_box[2]), fmt_pdf_num(media_box[3]),
            contents,
        );
        self.bytes.extend_from_slice(body.as_bytes());
    }

    fn write_pages_obj(&mut self, id: usize, kids: &[usize]) {
        self.record_offset(id);
        let kids_str = kids
            .iter()
            .map(|k| format!("{} 0 R", k))
            .collect::<Vec<_>>()
            .join(" ");
        let body = format!(
            "{} 0 obj\n<< /Type /Pages /Kids [{}] /Count {} >>\nendobj\n",
            id, kids_str, kids.len()
        );
        self.bytes.extend_from_slice(body.as_bytes());
    }

    fn write_catalog_obj(&mut self, id: usize, pages: usize) {
        self.record_offset(id);
        let body = format!(
            "{} 0 obj\n<< /Type /Catalog /Pages {} 0 R >>\nendobj\n",
            id, pages
        );
        self.bytes.extend_from_slice(body.as_bytes());
    }

    fn write_xref_and_trailer(&mut self, root: usize) {
        let xref_offset = self.bytes.len();
        let n = self.offsets.len();
        let header = format!("xref\n0 {}\n0000000000 65535 f \n", n + 1);
        self.bytes.extend_from_slice(header.as_bytes());
        for off in &self.offsets {
            let line = format!("{:010} 00000 n \n", off.unwrap_or(0));
            self.bytes.extend_from_slice(line.as_bytes());
        }
        let trailer = format!(
            "trailer\n<< /Size {} /Root {} 0 R >>\nstartxref\n{}\n%%EOF\n",
            n + 1, root, xref_offset
        );
        self.bytes.extend_from_slice(trailer.as_bytes());
    }

    pub(super) fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }
}

fn fmt_pdf_num(n: f64) -> String {
    let v = if n.is_finite() { n } else { 0.0 };
    let rounded = (v * 10000.0).round() / 10000.0;
    if rounded == rounded.trunc() {
        format!("{:.0}", rounded)
    } else {
        let f = format!("{:.4}", rounded);
        f.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// What poppler's `program` answers about a page, and that it has nothing to complain
/// of. None where this machine has no such program, or another family's of the same
/// name (Git for Windows brings Xpdf's `pdftotext`, which reads no pipe); CI says on
/// one lane that it must (`JAS_PRINTED_PAGES=required`).
#[cfg(test)]
pub(crate) fn of_a_reader(program: &str, args: &[&str], pdf: &[u8]) -> Option<Vec<u8>> {
    use std::{io::Write, process::{Command, Stdio}};
    let version = Command::new(program).arg("-v").output();
    let lacking = match version {
        Ok(v) if [&v.stderr, &v.stdout].iter().any(|said| String::from_utf8_lossy(said).contains("poppler")) => None,
        Ok(v) => Some(format!("it is not poppler's: {}", String::from_utf8_lossy(&v.stderr).lines().next().unwrap_or_default())),
        Err(e) => Some(e.to_string()),
    };
    if let Some(why) = lacking {
        assert!(std::env::var("JAS_PRINTED_PAGES").as_deref() != Ok("required"), "JAS_PRINTED_PAGES is required, and {program} is not here: {why}");
        eprintln!("NOT RUN: no {program} here ({why})");
        return None;
    }
    let mut run = Command::new(program).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    run.stdin.take().unwrap().write_all(pdf).unwrap();
    let out = run.wait_with_output().unwrap();
    assert!(out.status.success() && out.stderr.is_empty(), "{program} says: {}", String::from_utf8_lossy(&out.stderr));
    Some(out.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::artboard::Artboard;
    use crate::document::print_preferences::{media_size_from, orientation_from, scaling_mode_from, PrintLayers};
    use std::rc::Rc;

    fn pdf_starts_with_header(bytes: &[u8]) -> bool {
        bytes.starts_with(b"%PDF-1.4\n")
    }

    fn pdf_ends_with_eof(bytes: &[u8]) -> bool {
        bytes.ends_with(b"%%EOF\n")
    }

    #[test]
    fn pdf_smoke_default_doc_is_valid_envelope() {
        let doc = Document::default();
        let bytes = document_to_pdf(&doc);
        assert!(pdf_starts_with_header(&bytes));
        assert!(pdf_ends_with_eof(&bytes));
        let s = String::from_utf8_lossy(&bytes);
        assert!(s.contains("/Type /Catalog"));
        assert!(s.contains("/Type /Pages"));
        assert!(s.contains("/Type /Page "));
        assert!(s.contains("xref"));
    }

    #[test]
    fn pdf_one_artboard_yields_one_page() {
        let doc = Document::default();
        let bytes = document_to_pdf(&doc);
        let s = String::from_utf8_lossy(&bytes);
        assert!(s.contains("/Count 1"), "expected /Count 1 in:\n{}", s);
    }

    #[test]
    fn pdf_n_artboards_yields_n_pages() {
        let mut doc = Document::default();
        doc.artboards = vec![
            Artboard {
                x: 0.0, y: 0.0, width: 100.0, height: 100.0,
                ..Artboard::default_with_id("a".into())
            },
            Artboard {
                x: 0.0, y: 200.0, width: 200.0, height: 200.0,
                ..Artboard::default_with_id("b".into())
            },
            Artboard {
                x: 0.0, y: 500.0, width: 50.0, height: 50.0,
                ..Artboard::default_with_id("c".into())
            },
        ];
        let bytes = document_to_pdf(&doc);
        let s = String::from_utf8_lossy(&bytes);
        assert!(s.contains("/Count 3"), "expected /Count 3");
        let count = s.matches("/Type /Page ").count();
        assert_eq!(count, 3, "expected 3 /Type /Page entries");
    }

    #[test]
    fn pdf_separations_emits_one_page_per_enabled_ink() {
        use crate::document::print_preferences::OutputMode;
        let mut doc = Document::default();
        doc.artboards = vec![Artboard {
            x: 0.0, y: 0.0, width: 100.0, height: 100.0,
            ..Artboard::default_with_id("a".into())
        }];
        doc.print_preferences.output.mode = OutputMode::Separations;
        // Default 4 process inks all enabled → 4 pages.
        let bytes = document_to_pdf(&doc);
        let s = String::from_utf8_lossy(&bytes);
        assert!(s.contains("/Count 4"), "expected /Count 4, got:\n{s}");
        // Page-info string includes each ink's name (escaped per PDF
        // string-literal rules — names are ASCII so no surprises).
        assert!(s.contains("(Process Cyan)"), "missing Cyan label");
        assert!(s.contains("(Process Magenta)"), "missing Magenta label");
        assert!(s.contains("(Process Yellow)"), "missing Yellow label");
        assert!(s.contains("(Process Black)"), "missing Black label");
    }

    #[test]
    fn pdf_separations_skips_unprinted_inks() {
        use crate::document::print_preferences::OutputMode;
        let mut doc = Document::default();
        doc.artboards = vec![Artboard {
            x: 0.0, y: 0.0, width: 100.0, height: 100.0,
            ..Artboard::default_with_id("a".into())
        }];
        doc.print_preferences.output.mode = OutputMode::Separations;
        // Disable Cyan + Magenta — should leave 2 pages (Yellow + Black).
        doc.print_preferences.output.inks[0].print = false;
        doc.print_preferences.output.inks[1].print = false;
        let bytes = document_to_pdf(&doc);
        let s = String::from_utf8_lossy(&bytes);
        assert!(s.contains("/Count 2"), "expected /Count 2, got:\n{s}");
        assert!(!s.contains("(Process Cyan)"), "should not contain Cyan");
        assert!(!s.contains("(Process Magenta)"), "should not contain Magenta");
        assert!(s.contains("(Process Yellow)"));
        assert!(s.contains("(Process Black)"));
    }

    #[test]
    fn pdf_separations_with_zero_enabled_inks_falls_back_to_composite() {
        use crate::document::print_preferences::OutputMode;
        let mut doc = Document::default();
        doc.artboards = vec![Artboard {
            x: 0.0, y: 0.0, width: 100.0, height: 100.0,
            ..Artboard::default_with_id("a".into())
        }];
        doc.print_preferences.output.mode = OutputMode::Separations;
        for ink in &mut doc.print_preferences.output.inks {
            ink.print = false;
        }
        let bytes = document_to_pdf(&doc);
        let s = String::from_utf8_lossy(&bytes);
        // Empty ink list shouldn't yield an empty PDF — friendlier
        // to fall through to the single composite page.
        assert!(s.contains("/Count 1"), "expected /Count 1, got:\n{s}");
    }

    #[test]
    fn pdf_composite_mode_unchanged_by_phase3_changes() {
        let doc = Document::default();
        // Composite is the default; ensure adding the Output sub-record
        // didn't perturb the page count.
        let bytes = document_to_pdf(&doc);
        let s = String::from_utf8_lossy(&bytes);
        assert!(s.contains("/Count 1"));
        assert!(!s.contains("(Process Cyan)"),
                "composite-mode page must not stamp ink labels");
    }

    #[test]
    fn pdf_default_flatness_emits_no_i_operator() {
        // Default flatness is 1.0 = PDF default; the emitter skips
        // emitting an ``i`` operator in that case so existing
        // content streams stay byte-equivalent.
        let doc = Document::default();
        let bytes = document_to_pdf(&doc);
        let s = String::from_utf8_lossy(&bytes);
        // Look for "<num> i\n" — but be lenient against unrelated
        // content. The default doc has no curves so no implicit
        // tolerance directive should appear.
        assert!(!s.contains(" i\n"),
                "default flatness must not emit an i operator:\n{s}");
    }

    #[test]
    fn pdf_non_default_flatness_emits_i_operator() {
        let mut doc = Document::default();
        doc.print_preferences.graphics.flatness = 5.0;
        let bytes = document_to_pdf(&doc);
        let s = String::from_utf8_lossy(&bytes);
        assert!(s.contains("5 i\n"),
                "expected ``5 i`` directive in content stream:\n{s}");
    }

    #[test]
    fn pdf_non_default_phase6_values_dont_break_output() {
        // Phase 6 v1 stores Advanced + Phase 6 DocumentSetup fields
        // but defers the rendering effects. This smoke-test pins
        // down that having non-default values doesn't crash the
        // emitter or produce malformed output — when the rendering
        // pipeline lands later it should slot into this same
        // envelope.
        use crate::document::print_preferences::{Advanced, FlattenerPreset};
        let mut doc = Document::default();
        doc.print_preferences.advanced = Advanced {
            print_as_bitmap: true,
            overprint_flattener_preset: FlattenerPreset::HighResolution,
        };
        doc.document_setup.simulate_colored_paper = true;
        doc.document_setup.paper_color = "#fff8e7".to_string();
        doc.document_setup.discard_white_overprint = true;
        doc.document_setup.transparency_flattener_preset = FlattenerPreset::HighResolution;
        let bytes = document_to_pdf(&doc);
        let s = String::from_utf8_lossy(&bytes);
        assert!(s.starts_with("%PDF-"), "expected PDF envelope:\n{s}");
        assert!(s.contains("%%EOF"), "expected EOF marker");
        // Default page count (1 composite page on the empty doc)
        // should still hold — Phase 6 doesn't change pagination.
        assert!(s.contains("/Count 1"), "expected /Count 1");
    }

    #[test]
    fn pdf_default_rendering_intent_emits_no_ri_operator() {
        // RelativeColorimetric is the PDF default; the emitter
        // skips emitting an ``ri`` operator in that case.
        let doc = Document::default();
        let bytes = document_to_pdf(&doc);
        let s = String::from_utf8_lossy(&bytes);
        assert!(!s.contains(" ri\n"),
                "default rendering intent must not emit an ri operator:\n{s}");
    }

    #[test]
    fn pdf_non_default_rendering_intent_emits_ri_operator() {
        use crate::document::print_preferences::RenderingIntent;
        let mut doc = Document::default();
        doc.print_preferences.color_management.rendering_intent =
            RenderingIntent::Perceptual;
        let bytes = document_to_pdf(&doc);
        let s = String::from_utf8_lossy(&bytes);
        assert!(s.contains("/Perceptual ri\n"),
                "expected ``/Perceptual ri`` directive:\n{s}");
    }

    #[test]
    fn pdf_rendering_intent_uses_pdf_camelcase_names() {
        use crate::document::print_preferences::RenderingIntent;
        for (intent, name) in &[
            (RenderingIntent::Perceptual, "Perceptual"),
            (RenderingIntent::Saturation, "Saturation"),
            (RenderingIntent::AbsoluteColorimetric, "AbsoluteColorimetric"),
        ] {
            let mut doc = Document::default();
            doc.print_preferences.color_management.rendering_intent = intent.clone();
            let bytes = document_to_pdf(&doc);
            let s = String::from_utf8_lossy(&bytes);
            let expected = format!("/{} ri\n", name);
            assert!(s.contains(&expected),
                    "expected `{}` in stream for {:?}:\n{}", expected, intent, s);
        }
    }

    #[test]
    fn pdf_flatness_is_clamped_to_pdf_max() {
        let mut doc = Document::default();
        doc.print_preferences.graphics.flatness = 1000.0;
        let bytes = document_to_pdf(&doc);
        let s = String::from_utf8_lossy(&bytes);
        // Per PDF 1.7 §8.4.3 the spec ceiling is 100.
        assert!(s.contains("100 i\n"),
                "expected clamped ``100 i`` directive:\n{s}");
    }

    #[test]
    fn pdf_ignore_artboards_collapses_to_one_page() {
        let mut doc = Document::default();
        doc.artboards = vec![
            Artboard {
                x: 0.0, y: 0.0, width: 100.0, height: 100.0,
                ..Artboard::default_with_id("a".into())
            },
            Artboard {
                x: 200.0, y: 200.0, width: 200.0, height: 200.0,
                ..Artboard::default_with_id("b".into())
            },
        ];
        doc.print_preferences.ignore_artboards = true;
        let bytes = document_to_pdf(&doc);
        let s = String::from_utf8_lossy(&bytes);
        assert!(s.contains("/Count 1"));
        assert!(
            s.contains("/MediaBox [0 0 400 400]"),
            "expected union media box; got:\n{}",
            s
        );
    }

    /// EXPORT.md, Scale and place: `fit_to_page` prints a page that is larger
    /// than the paper smaller, all of it alike. The cases are shared with the Mac.
    #[test]
    fn fit_to_page_shrinks_a_page_to_the_paper() {
        let raw = include_str!(concat!("../../../test_fixtures/", "print/fit_to_page.json"));
        let cases: serde_json::Value = serde_json::from_str(raw).unwrap();
        let cases = cases["cases"].as_array().unwrap();
        assert!(cases.len() >= 12);
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let pair = |v: &serde_json::Value| (v[0].as_f64().unwrap(), v[1].as_f64().unwrap());
            let mut doc = Document::default();
            let (width, height) = pair(&case["artboard"]);
            doc.artboards = vec![Artboard { x: 50.0, y: 60.0, width, height, ..Artboard::default_with_id("a".into()) }];
            let p = &mut doc.print_preferences;
            p.scaling_mode = scaling_mode_from(case["scaling_mode"].as_str().unwrap_or("fit_to_page")).unwrap();
            p.media_size = media_size_from(case["media_size"].as_str().unwrap()).unwrap();
            p.orientation = orientation_from(case["orientation"].as_str().unwrap_or("portrait")).unwrap();
            p.auto_rotate = case["auto_rotate"].as_bool().unwrap_or(true);
            if !case["custom"].is_null() { (p.media_width, p.media_height) = pair(&case["custom"]); }
            p.marks_and_bleed.trim_marks = case["trim_marks"].as_bool().unwrap_or(false);
            p.marks_and_bleed.mark_offset = 6.0;
            let bytes = document_to_pdf(&doc);
            let s = String::from_utf8_lossy(&bytes);
            let (w, h) = pair(&case["page"]);
            let want = format!("/MediaBox [0 0 {} {}]", fmt_pdf_num(w), fmt_pdf_num(h));
            assert!(s.contains(&want), "{name}: no {want} in\n{s}");
            let scaled = case["scale"].as_f64().map(|f| format!("{0} 0 0 {0} 0 0 cm", fmt_pdf_num(f)));
            match scaled {
                Some(cm) => assert!(s.contains(&cm), "{name}: no {cm} in\n{s}"),
                None => assert!(!s.contains(" 0 0 cm\n"), "{name}: nothing is scaled in\n{s}"),
            }
        }
    }

    #[test]
    fn pdf_print_layers_filters_invisible() {
        let mut doc = Document::default();
        doc.layers.push(Element::Layer(LayerElem {
            children: vec![Rc::new(Element::Rect(RectElem {
                x: 10.0,
                y: 10.0,
                width: 50.0,
                height: 50.0,
                rx: 0.0,
                ry: 0.0,
                fill: Some(Fill {
                    color: Color::Rgb { r: 1.0, g: 0.0, b: 0.0, a: 1.0 },
                    opacity: 1.0,
                }),
                stroke: None,
                common: CommonProps::default(),
                fill_gradient: None,
                stroke_gradient: None,
            }))],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps {
                visibility: Visibility::Invisible,
                ..Default::default()
            },
            color: None, prints: true,
        }));
        let bytes = document_to_pdf(&doc);
        let s = String::from_utf8_lossy(&bytes);
        assert!(
            !s.contains("1 0 0 rg"),
            "invisible layer leaked into PDF:\n{}",
            s
        );

        doc.print_preferences.print_layers = PrintLayers::All;
        let bytes2 = document_to_pdf(&doc);
        let s2 = String::from_utf8_lossy(&bytes2);
        assert!(
            s2.contains("1 0 0 rg"),
            "All filter should include red rect"
        );
    }

    /// EXPORT.md, What is drawn: hidden layers and layers that are not for print.
    #[test]
    fn print_layers_says_which_layers_are_printed() {
        let raw = include_str!(concat!("../../../test_fixtures/", "print/which_layers.json"));
        let corpus: serde_json::Value = serde_json::from_str(raw).unwrap();
        assert_eq!(corpus["svg"], "layers_hidden_and_not_for_print.svg");
        let mut doc = crate::geometry::svg::svg_to_document(include_str!(
            "../../../test_fixtures/svg/layers_hidden_and_not_for_print.svg"));
        let cases = corpus["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 3);
        for case in cases {
            doc.print_preferences.print_layers = crate::document::print_preferences::print_layers_from(case["print_layers"].as_str().unwrap()).unwrap();
            let pdf = document_to_pdf(&doc);
            let page = String::from_utf8_lossy(&pdf);
            let printed: Vec<&String> = corpus["marks"].as_object().unwrap().iter().filter(|(_, m)| {
                let c: Vec<String> = m["color"].as_array().unwrap().iter()
                    .map(|v| super::fmt_pdf_num(v.as_f64().unwrap())).collect();
                page.contains(&format!("{} rg", c.join(" ")))
            }).map(|(name, _)| name).collect();
            let mut said: Vec<&str> = case["printed"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
            said.sort_unstable();
            let mut printed: Vec<&str> = printed.iter().map(|n| n.as_str()).collect();
            printed.sort_unstable();
            assert_eq!(printed, said, "{}", case["print_layers"]);
        }
    }

    #[test]
    fn pdf_quad_to_cubic_endpoint_correct() {
        let p0 = (0.0, 0.0);
        let pc = (10.0, 10.0);
        let p1 = (20.0, 0.0);
        let (cp1, cp2) = quad_to_cubic_cps(p0, pc, p1);
        // cp1 = p0 + 2/3 * (pc - p0)
        let expected_cp1 = (
            p0.0 + 2.0 / 3.0 * (pc.0 - p0.0),
            p0.1 + 2.0 / 3.0 * (pc.1 - p0.1),
        );
        assert!((cp1.0 - expected_cp1.0).abs() < 1e-9);
        assert!((cp1.1 - expected_cp1.1).abs() < 1e-9);
        // cp2 = p1 + 2/3 * (pc - p1)
        let expected_cp2 = (
            p1.0 + 2.0 / 3.0 * (pc.0 - p1.0),
            p1.1 + 2.0 / 3.0 * (pc.1 - p1.1),
        );
        assert!((cp2.0 - expected_cp2.0).abs() < 1e-9);
        assert!((cp2.1 - expected_cp2.1).abs() < 1e-9);
    }

    /// PINS WHAT NO OPENED DOCUMENT REACHES. The exporter writes an arc as the
    /// straight line to its end, as JasSwift's does (`PDF.swift`). Until
    /// 2026-12-18 every rounded shape from another program came this way; since
    /// then a file's arcs, and those of work saved in the app, are opened as
    /// curves (`path_ops::plain_segments`), which the exporter writes as curves.
    /// An arc that still comes here was put in the document by the program, and
    /// whoever writes one first turns it into curves and replaces this test.
    #[test]
    fn an_arc_exports_as_a_straight_line_and_the_ports_only_agree_here() {
        let mut out = String::new();
        push_path(&mut out, &[
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::ArcTo {
                rx: 10.0, ry: 10.0, x_rotation: 0.0,
                large_arc: false, sweep: true, x: 20.0, y: 0.0,
            },
        ]);

        // A line operator to the endpoint, and NOT a curve operator.
        assert!(out.contains(" l\n") || out.ends_with("l\n"),
                "expected a straight-line operator for the arc, got: {out:?}");
        assert!(!out.contains("c\n"),
                "a curve operator means the exporter draws arcs now, so this \
                 pin should be replaced by a real arc assertion: {out:?}");

        // The endpoint is the only part of the arc that survives. Every other
        // parameter -- both radii, rotation, large-arc and sweep -- is dropped,
        // which is why the fallback is a CHORD and not an approximation.
        assert!(out.contains("20") && out.contains('0'),
                "the endpoint must survive even though the curvature does not: {out:?}");
    }

    /// Printed as where the platform has no face to give, so that its letters can be read here.
    fn in_standard_faces(doc: &Document) -> Vec<u8> {
        document_to_pdf_in(doc, &(Rc::new(|_: &str| vec![]) as Faces))
    }

    /// The effective text matrix at the `Tj` that shows `needle`, computed
    /// by applying each `Td`/`Tm` in its BT…ET block the way a PDF reader
    /// does (PDF 1.7 §9.4.2: `Td` translates the line matrix, `Tm` REPLACES
    /// both matrices). Returns `[a b c d e f]`.
    fn text_matrix_at(stream: &str, needle: &str) -> [f64; 6] {
        let bt = stream.find(&format!("({needle}) Tj")).expect("needle shown");
        let start = stream[..bt].rfind("BT\n").expect("inside a BT block");
        let mut tlm = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        for line in stream[start..bt].lines() {
            let toks: Vec<&str> = line.split_whitespace().collect();
            match toks.last() {
                Some(&"Td") => {
                    let (tx, ty): (f64, f64) = (toks[0].parse().unwrap(), toks[1].parse().unwrap());
                    tlm[4] += tx * tlm[0] + ty * tlm[2];
                    tlm[5] += tx * tlm[1] + ty * tlm[3];
                }
                Some(&"Tm") => {
                    for i in 0..6 { tlm[i] = toks[i].parse().unwrap(); }
                }
                _ => {}
            }
        }
        tlm
    }

    /// A text element is shown at its own (x, y), glyphs upright under the
    /// page's y-flip. Until this arm, `emit_text` wrote `x y Td` and then
    /// `1 0 0 -1 0 0 Tm`, and the `Tm` threw the translation away, so every
    /// label in every export landed at the artwork origin.
    #[test]
    fn a_text_is_shown_at_its_own_position() {
        let svg = r#"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width="400" height="400"><text x="120" y="260" font-size="12">HELLO</text></svg>"#;
        let doc = crate::geometry::svg::svg_to_document(svg);
        let t = doc.layers.iter().find_map(|l| match l {
            Element::Layer(g) => g.children.iter().find_map(|c| match &**c {
                Element::Text(t) => Some(t.clone()),
                _ => None,
            }),
            _ => None,
        }).expect("one text");
        assert!(t.x > 1.0 && t.y > 1.0, "fixture must sit away from the origin: ({}, {})", t.x, t.y);
        // The PDF text origin is the BASELINE. The model's `y` is the top of
        // the line box, so the expected point comes from the source file's
        // own `x`/`y` (the SVG baseline, px -> pt), never from the model.
        let (bx, by) = (120.0 * 72.0 / 96.0, 260.0 * 72.0 / 96.0);
        assert!((t.y - by).abs() > 1.0, "fixture must separate the line top from the baseline");
        let bytes = in_standard_faces(&doc);
        let s = String::from_utf8_lossy(&bytes);
        let m = text_matrix_at(&s, "HELLO");
        assert!((m[4] - bx).abs() < 1e-3 && (m[5] - by).abs() < 1e-3,
            "text origin ({}, {}) != source baseline ({bx}, {by})", m[4], m[5]);
        assert_eq!((m[0], m[1], m[2], m[3]), (1.0, 0.0, 0.0, -1.0), "glyphs re-flipped upright");
    }

    /// Bold and italic text print in the matching standard face. Until this
    /// arm every text used `/F1` (Helvetica), so a bold title printed regular.
    #[test]
    fn a_text_prints_in_its_weight_and_style() {
        for (attrs, face) in [
            ("", "Helvetica"),
            (r#"font-weight="bold""#, "Helvetica-Bold"),
            (r#"font-weight="700""#, "Helvetica-Bold"),
            (r#"font-style="italic""#, "Helvetica-Oblique"),
            (r#"font-weight="bold" font-style="oblique""#, "Helvetica-BoldOblique"),
            (r#"font-family="Georgia""#, "Times-Roman"),
            (r#"font-family="Courier New, monospace" font-weight="bold""#, "Courier-Bold"),
        ] {
            let svg = format!(r#"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width="400" height="400"><text x="10" y="20" font-size="12" {attrs}>FACE</text></svg>"#);
            let s = String::from_utf8_lossy(&in_standard_faces(&crate::geometry::svg::svg_to_document(&svg))).to_string();
            let tj = s.find("(FACE) Tj").expect("shown");
            let bt = s[..tj].rfind("BT\n/F").expect("its BT");
            let font = s[bt + 5..].split_whitespace().next().unwrap();
            assert!(s.contains(&format!("\n{font} 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /{face} /Encoding /WinAnsiEncoding >>")),
                "`{attrs}` is not shown in {face}:\n{}", &s[bt..tj]);
        }
    }

    /// Each line of a text is printed where the canvas has it.
    #[test]
    fn a_text_of_two_lines_prints_both() {
        let mut doc = crate::geometry::svg::svg_to_document("<svg xmlns=\"http://www.w3.org/2000/svg\"><text x=\"10\" y=\"20\" font-size=\"12\">one</text></svg>");
        let Element::Text(mut t) = doc.get_element(&vec![0, 0]).unwrap().clone() else { panic!("a text") };
        t.tspans[0].content = "one\ntwo".into();
        doc = doc.replace_element(&vec![0, 0], Element::Text(t));
        let s = String::from_utf8_lossy(&in_standard_faces(&doc)).into_owned();
        let (one, two) = (text_matrix_at(&s, "one"), text_matrix_at(&s, "two"));
        // 12 px is 9 pt, and a line is 1.2 sizes from the next.
        assert!(one[4] == two[4] && (two[5] - one[5] - 10.8).abs() < 1e-3, "{one:?} {two:?}");
    }

    /// The least miter limit PDF has is 1, and a reader may refuse a file with less.
    #[test]
    fn a_miter_limit_is_at_least_one() {
        let b = stroked_block(r##"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><line x1="0" y1="0" x2="80" y2="0" stroke="#000000" stroke-width="4" stroke-miterlimit="0"/></svg>"##);
        assert!(b.contains("\n1 M\n"), "{b}");
    }

    /// The one stroked block of a single-element document: from its `q` to
    /// the stroke operator.
    fn stroked_block(svg: &str) -> String {
        let doc = crate::geometry::svg::svg_to_document(svg);
        let s = String::from_utf8_lossy(&document_to_pdf(&doc)).to_string();
        let end = s.find("\nS\n").expect("a stroke operator");
        let start = s[..end].rfind("q\n").expect("its q");
        s[start..end].to_string()
    }

    /// A stroke's dash, cap, join and miter limit reach the PDF. Until this
    /// arm the exporter set colour and width only, so a dashed line printed
    /// solid and every cap and join printed as PDF's defaults.
    #[test]
    fn a_stroke_prints_its_dash_cap_and_join() {
        let b = stroked_block(r##"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><line x1="0" y1="0" x2="80" y2="0" stroke="#000000" stroke-width="4" stroke-dasharray="8 4" stroke-linecap="round" stroke-linejoin="bevel" stroke-miterlimit="4"/></svg>"##);
        // Lengths arrive in px and are stored in pt (x 0.75).
        assert!(b.contains("[6 3] 0 d\n"), "dash:\n{b}");
        assert!(b.contains("1 J\n"), "round cap:\n{b}");
        assert!(b.contains("2 j\n"), "bevel join:\n{b}");
        assert!(b.contains("4 M\n"), "miter limit:\n{b}");
    }

    #[test]
    fn a_stroke_prints_its_dash_offset_with_non_negative_phase() {
        // Positive offset: 4px -> 3pt.
        let pos = stroked_block(r##"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><line x1="0" y1="0" x2="80" y2="0" stroke="#000000" stroke-width="4" stroke-dasharray="16 16" stroke-dashoffset="4"/></svg>"##);
        assert!(pos.contains("[12 12] 3 d\n"), "positive phase:\n{pos}");
        // Negative offset wraps modulo period (24pt): -6pt -> +18pt.
        let neg = stroked_block(r##"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><line x1="0" y1="0" x2="80" y2="0" stroke="#000000" stroke-width="4" stroke-dasharray="16 16" stroke-dashoffset="-8"/></svg>"##);
        assert!(neg.contains("[12 12] 18 d\n"), "negative phase wrapped:\n{neg}");
        // Odd-length dash array doubled when offset != 0: [12] -> [12 12], -6pt -> 18pt.
        let odd = stroked_block(r##"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><line x1="0" y1="0" x2="80" y2="0" stroke="#000000" stroke-width="4" stroke-dasharray="16" stroke-dashoffset="-8"/></svg>"##);
        assert!(odd.contains("[12 12] 18 d\n"), "odd array doubled with phase:\n{odd}");
    }

    /// A default stroke writes none of them, so every export made before
    /// this arm is byte-identical.
    #[test]
    fn a_default_stroke_writes_no_style_operators() {
        let b = stroked_block(r##"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><line x1="0" y1="0" x2="80" y2="0" stroke="#000000" stroke-width="4" stroke-miterlimit="10"/></svg>"##);
        for op in [" d\n", " J\n", " j\n", " M\n"] {
            assert!(!b.contains(op), "default stroke wrote `{}`:\n{b}", op.trim());
        }
    }

    /// An anchored text is printed with the anchor's point of its line, measured as it
    /// is drawn, where the anchor is. Windows measures by its own face, so no width is
    /// written here: `pdf_faces` holds the others'.
    #[test]
    fn an_anchored_text_is_shown_at_its_anchored_left() {
        for (anchor, k) in [("middle", 0.5), ("end", 1.0)] {
            let svg = format!(r#"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width="400" height="400"><text x="120" y="260" font-size="12" text-anchor="{anchor}">HELLO</text></svg>"#);
            let doc = crate::geometry::svg::svg_to_document(&svg);
            let t = doc.layers.iter().find_map(|l| match l {
                Element::Layer(g) => g.children.iter().find_map(|c| match &**c {
                    Element::Text(t) => Some(t.clone()),
                    _ => None,
                }),
                _ => None,
            }).expect("one text");
            let w = crate::text_measure::on_a_page(crate::text_measure::page_measurer,
                || crate::text_measure::try_make_measurer("normal normal sans-serif", t.font_size).expect("a page has one"))("HELLO");
            let s = String::from_utf8_lossy(&in_standard_faces(&doc)).to_string();
            let m = text_matrix_at(&s, "HELLO");
            let want = 120.0 * 72.0 / 96.0 - k * w;
            assert!((m[4] - want).abs() < 1e-3, "{anchor}: origin x {} != {want}", m[4]);
        }
    }

    /// Row 612 (web): a line with letters that are drawn as their neighbours have them
    /// (Hebrew, Arabic, Devanagari) is a picture at 288 dpi (4 px/pt) with invisible
    /// (`3 Tr`) searchable text; an emoji is one by itself, and the letters round it stay
    /// letters; plain Latin has none. Asked of `pdftotext` and `pdftoppm` where they are.
    #[test]
    fn unprintable_scripts_and_emoji_emit_288dpi_picture_and_searchable_hidden_text() {
        use std::cell::RefCell;
        let svg = r#"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 200" width="640" height="200">
  <text x="10" y="32" font-family="Arial" font-size="20" fill="rgb(30,60,90)" stroke="none">עברית  العربية  हिन्दी</text>
  <text x="10" y="170" font-family="Arial" font-size="20" fill="rgb(30,60,90)" stroke="none">שנת 2026 טובה (מאוד) 15.3 סוף</text>
  <text x="10" y="78" font-family="Apple Color Emoji" font-size="20" fill="rgb(30,60,90)" stroke="none">Emoji 😀 end</text>
  <text x="10" y="124" font-family="sans-serif" font-size="20" fill="rgb(30,60,90)" stroke="none">The plain face, AVATAR</text>
</svg>"#;
        let doc = crate::geometry::svg::svg_to_document(svg);
        let calls: Rc<RefCell<Vec<(String, f64)>>> = Rc::new(RefCell::new(Vec::new()));
        let seen = calls.clone();
        let pictures: Pictures = Rc::new(move |run: &RasterRun<'_>| {
            seen.borrow_mut().push((run.text.to_string(), run.scale));
            let w = 8u32;
            let h = 4u32;
            Some(RunPicture {
                rect: Rect { x: run.x, y: run.y - run.size, w: 120.0, h: run.size * 1.2 },
                advance: 120.0,
                width: w,
                height: h,
                rgb: vec![30, 60, 90].repeat((w * h) as usize),
                alpha: (0..(w * h)).map(|i| if i % 2 == 0 { 255 } else { 128 }).collect(),
            })
        });
        let faces: Faces = Rc::new(|_| vec![]);
        let pdf = document_to_pdf_with(&doc, &faces, Some(pictures));

        let recorded = calls.borrow();
        assert_eq!(recorded.len(), 3, "only the 3 unprintable runs may be rasterized, got: {recorded:?}");
        assert_eq!(recorded[0].0, "עברית  العربية  हिन्दी");
        assert_eq!(recorded[1].0, "שנת 2026 טובה (מאוד) 15.3 סוף");
        assert_eq!(recorded[2].0, "😀");
        assert!((recorded[0].1 - 4.0).abs() < 1e-6, "288 dpi = 4.0 px/pt, got {}", recorded[0].1);
        assert!((recorded[1].1 - 4.0).abs() < 1e-6, "288 dpi = 4.0 px/pt, got {}", recorded[1].1);

        let text = String::from_utf8_lossy(&pdf);
        assert_eq!(text.matches("/ColorSpace /DeviceRGB /BitsPerComponent 8 /SMask").count(), 3, "3 RGB+SMask pictures");
        assert_eq!(text.matches("3 Tr\n").count(), 3, "3 invisible text overlays");
        assert!(text.contains("/ToUnicode"), "hidden font must carry /ToUnicode");
        assert!(text.contains("(The plain face, AVATAR) Tj"), "plain Latin control must stay letters");
        assert!(text.contains("(Emoji ) Tj") && text.contains("( end) Tj"), "the letters beside an emoji stay letters");
        assert!(!text.contains("?) Tj"), "no question-mark fallback for scripts");

        // A reader finds the words, and draws the page.
        if let Some(out) = of_a_reader("pdftotext", &["-", "-"], &pdf) {
            let extracted = String::from_utf8_lossy(&out);
            for word in ["עברית", "العربية", "हिन्दी", "שנת", "2026", "טובה", "15.3", "סוף", "Emoji", "😀", "end", "The plain face, AVATAR"] {
                assert!(extracted.contains(word), "pdftotext missing {word:?} in {extracted:?}");
            }
        }
        if let Some(out) = of_a_reader("pdftoppm", &["-png", "-singlefile"], &pdf) {
            assert!(out.starts_with(b"\x89PNG\r\n\x1a\n"), "pdftoppm produced valid PNG");
        }
    }

    /// A sign made of several (a keycap, a heart with the mark that makes it a picture)
    /// is one picture, though the text's own face has the first of them; and where the
    /// platform makes no picture of it, the page is the one of a platform that makes none.
    #[test]
    fn a_sign_of_several_letters_is_one_picture() {
        use crate::geometry::font_file::boxes;
        use std::cell::RefCell;
        let file = Rc::new(boxes::font(&boxes::tables()).unwrap());
        assert!(file.glyph('A').is_some() && file.glyph('\u{20e3}').is_none(), "the control: the face has the letter and not its cap");
        let faces: Faces = Rc::new(move |_: &str| vec![PrintedFace { file: file.clone(), thicker: 0.0, slant: 0.0, only: None }]);
        // The codes of the letters a page shows, one after another.
        let shown = |pdf: &[u8]| -> String {
            let codes: String = String::from_utf8_lossy(pdf).lines().filter(|l| l.ends_with(" TJ") || l.ends_with(" Tj"))
                .flat_map(|l| l.split(['<', '(']).skip(1).map(|c| c.split(['>', ')']).next().unwrap().to_string()).collect::<Vec<_>>()).collect();
            assert!(codes.len() > 8, "the control: letters are shown: {codes}");
            codes
        };
        for (words, want) in [
            ("BA\u{20e3}B", vec!["A\u{20e3}"]),
            ("A\u{fe0f}\u{20e3} B", vec!["A\u{fe0f}\u{20e3}"]),
            // Next to one another they are one picture, as two of any other sign are.
            ("A\u{20e3}B\u{20e3}", vec!["A\u{20e3}B\u{20e3}"]),
        ] {
            let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\"><text x=\"10\" y=\"20\" font-size=\"12\" fill=\"rgb(0,0,0)\" stroke=\"none\">{words}</text></svg>");
            let doc = crate::geometry::svg::svg_to_document(&svg);
            let calls: Rc<RefCell<Vec<String>>> = Rc::default();
            let page = |made: bool| {
                let seen = calls.clone();
                document_to_pdf_with(&doc, &faces, Some(Rc::new(move |run: &RasterRun<'_>| {
                    seen.borrow_mut().push(run.text.to_string());
                    made.then(|| RunPicture { rect: Rect { x: run.x, y: run.y - run.size, w: 12.0, h: run.size }, advance: 12.0, width: 1, height: 1, rgb: vec![0; 3], alpha: vec![255] })
                })))
            };
            page(true);
            assert_eq!(*calls.borrow(), want, "{words:?}");
            assert_eq!(shown(&page(false)), shown(&document_to_pdf_with(&doc, &faces, None)), "{words:?}: a picture that was not made");
        }
    }

    /// Row 678: a text with a stroke is on the page of a platform that has no outlines
    /// of its letters (the web): the letters themselves are stroked, over their inside,
    /// wherever letters are drawn.
    #[cfg(not(all(feature = "d2d", windows)))]
    #[test]
    fn a_text_with_a_stroke_is_on_the_page() {
        let paint = r#"font-family="Arial" font-size="20" stroke="rgb(0,0,255)" stroke-width="2" stroke-linejoin="round""#;
        let framed = r#"style="inline-size: 200px; white-space: pre-wrap;" jas:box-height="160""#;
        for (place, body, words) in [
            ("a line", format!(r#"<text x="10" y="40" FILL {paint}>Both</text>"#), vec!["Both"]),
            ("a line in two styles", format!(r#"<text x="10" y="40" FILL {paint}>Bo<tspan font-weight="bold">th</tspan></text>"#), vec!["Bo", "th"]),
            ("letters turned one by one", format!(r#"<text x="10" y="40" rotate="30" FILL {paint}>Hi</text>"#), vec!["H", "i"]),
            ("a frame", format!(r#"<text x="10" y="40" {framed} FILL {paint}>Both</text>"#), vec!["Both"]),
            ("a path", format!(r#"<text FILL {paint}><textPath path="M10 60 L300 60">Hi</textPath></text>"#), vec!["H", "i"]),
        ] {
            for (fill, inside) in [(r#"fill="rgb(255,0,0)""#, true), (r#"fill="none""#, false)] {
                let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 400 200" width="400" height="200">{}</svg>"#, body.replace("FILL", fill));
                let s = String::from_utf8_lossy(&in_standard_faces(&crate::geometry::svg::svg_to_document(&svg))).into_owned();
                for word in &words {
                    let shown: Vec<&str> = s.split("BT\n").skip(1).filter(|b| b.split("ET\n").next().unwrap().contains(&format!("({word}) Tj"))).collect();
                    assert_eq!(shown.len(), 1 + inside as usize, "{place}, {fill}: {word} is shown {} times\n{s}", shown.len());
                    let edge = shown.last().unwrap().split("ET\n").next().unwrap();
                    assert!(edge.contains("1.5 w\n1 j\n") && edge.contains("1 Tr\n"), "{place}, {fill}: {word} has no edge: {edge}");
                    assert!(!inside || !shown[0].split("ET\n").next().unwrap().contains(" Tr\n"), "{place}: the inside is a plain one");
                }
                assert_eq!((s.contains("0 0 1 RG\n"), s.contains("1 0 0 rg\n")), (true, inside), "{place}, {fill}");
            }
            // An edge of no width is none: on a page a width of 0 is the thinnest line there is.
            let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 400 200" width="400" height="200">{}</svg>"#,
                body.replace("FILL", r#"fill="rgb(255,0,0)""#).replace(r#"stroke-width="2""#, r#"stroke-width="0""#));
            let s = String::from_utf8_lossy(&in_standard_faces(&crate::geometry::svg::svg_to_document(&svg))).into_owned();
            assert_eq!((s.contains("1 0 0 rg\n"), s.contains(" Tr\n")), (true, false), "{place}, with an edge of no width\n{s}");
        }
    }

    /// An edge that a page cannot hold as letters is a picture of the edge, by its own
    /// width, over the picture of the inside; and the text is said once for both.
    #[cfg(not(all(feature = "d2d", windows)))]
    #[test]
    fn a_stroked_line_that_is_a_picture_is_said_once() {
        use std::cell::RefCell;
        for (fill, want) in [("rgb(30,60,90)", vec![None, Some(1.5)]), ("none", vec![Some(1.5)])] {
            let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400" height="200"><text x="10" y="30" font-family="Arial" font-size="20" fill="{fill}" stroke="rgb(200,0,0)" stroke-width="2">עברית</text></svg>"#);
            let calls: Rc<RefCell<Vec<Option<f64>>>> = Rc::default();
            let seen = calls.clone();
            let pictures: Pictures = Rc::new(move |run: &RasterRun<'_>| {
                seen.borrow_mut().push(run.edge.map(|s| s.width));
                Some(RunPicture { rect: Rect { x: run.x, y: run.y - run.size, w: 60.0, h: run.size }, advance: 60.0, width: 2, height: 2, rgb: vec![200; 12], alpha: vec![200; 4] })
            });
            let pdf = document_to_pdf_with(&crate::geometry::svg::svg_to_document(&svg), &(Rc::new(|_: &str| vec![]) as Faces), Some(pictures));
            assert_eq!(*calls.borrow(), want, "fill {fill}");
            assert_eq!(String::from_utf8_lossy(&pdf).matches("3 Tr\n").count(), 1, "fill {fill}: the text is said once");
        }
    }

    /// Row 679: a hyphen that only says where a word may be broken is not a letter: no
    /// face prints it, it has no width, and the word is found whole.
    #[test]
    fn a_soft_hyphen_is_not_printed() {
        use crate::geometry::font_file::boxes;
        let doc = crate::geometry::svg::svg_to_document("<svg xmlns=\"http://www.w3.org/2000/svg\"><text x=\"10\" y=\"20\" font-size=\"12\" fill=\"rgb(0,0,0)\" stroke=\"none\">so\u{ad}ft</text></svg>");
        let s = String::from_utf8_lossy(&in_standard_faces(&doc)).into_owned();
        assert!(s.contains("(soft) Tj"), "{s}");
        // A face that has one: the box of a B stands for it.
        let mut of = boxes::tables();
        let cmap = of.get_mut(b"cmap").unwrap();
        for at in [12 + 14 + 4, 12 + 16 + 8 + 4] { cmap[at..at + 2].copy_from_slice(&0xadu16.to_be_bytes()); }
        cmap[12 + 16 + 16 + 4..][..2].copy_from_slice(&4u16.wrapping_sub(0xad).to_be_bytes());
        let file = Rc::new(boxes::font(&of).unwrap());
        assert_eq!(file.glyph('\u{ad}'), Some(4), "the control: the face has the letter");
        let faces: Faces = Rc::new(move |_: &str| vec![PrintedFace { file: file.clone(), thicker: 0.0, slant: 0.0, only: None }]);
        let page = |words: &str| {
            let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\"><text x=\"10\" y=\"20\" font-size=\"12\" fill=\"rgb(0,0,0)\" stroke=\"none\">{words}</text></svg>");
            document_to_pdf_in(&crate::geometry::svg::svg_to_document(&svg), &faces)
        };
        assert!(page("A\u{ad}B") == page("AB"), "the page of a word with one is the page of the word without");
    }

    /// A scaled complex-script run rasterizes at 288 dpi ON THE PAGE (4 × page scale),
    /// and an opacity/blend mode on the run carries into the image's ExtGState.
    #[test]
    fn scaled_and_faded_picture_run_keeps_page_dpi_alpha_and_blend() {
        use std::cell::RefCell;
        let svg = r#"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400" height="200">
  <g transform="scale(2)">
    <text x="10" y="30" font-family="Arial" font-size="20" fill="rgb(30,60,90)" fill-opacity="0.4" style="mix-blend-mode:multiply">עברית</text>
  </g>
</svg>"#;
        let doc = crate::geometry::svg::svg_to_document(svg);
        let scale_seen = Rc::new(RefCell::new(0.0f64));
        let slot = scale_seen.clone();
        let pictures: Pictures = Rc::new(move |run: &RasterRun<'_>| {
            *slot.borrow_mut() = run.scale;
            Some(RunPicture {
                rect: Rect { x: run.x, y: run.y - run.size, w: 60.0, h: run.size },
                advance: 60.0,
                width: 4,
                height: 4,
                rgb: vec![30, 60, 90].repeat(16),
                alpha: vec![200; 16],
            })
        });
        let faces: Faces = Rc::new(|_: &str| vec![]);
        let pdf = document_to_pdf_with(&doc, &faces, Some(pictures));
        assert!((*scale_seen.borrow() - 8.0).abs() < 1e-6, "2x scaled text must rasterize at 8.0 px/local-unit (= 288 dpi on page), got {}", *scale_seen.borrow());
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/ca 0.4"), "fill-opacity must ride on image ExtGState: {text}");
        assert!(text.contains("/BM /Multiply"), "blend mode must ride on image ExtGState: {text}");
    }
}

