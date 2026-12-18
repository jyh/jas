//! Minimal PDF emitter (PRINT.md §Phase 1B).
//!
//! Writes a self-contained PDF 1.4 byte stream. Hand-rolled rather
//! than depending on a heavy library so the wasm32 target stays
//! light. Phase 1B coverage:
//!
//! - Artboards as pages (one page per artboard, in document order),
//!   unless `print_preferences.ignore_artboards = true` (then one
//!   page covering union of artboards).
//! - Per-page MediaBox = artboard rect.
//! - Element types: paths (fill + stroke), rect, line, circle,
//!   ellipse, polyline, polygon, groups, layers (transforms only).
//!   Text is basic single-tspan with the standard 14 PDF fonts
//!   (Helvetica only in Phase 1).
//! - Solid fills and strokes (no gradients), composite RGB only.
//! - `print_layers` enum filters layer subtrees on emit. Layer.print
//!   is not yet a field on LayerElem (LAYER_PRINT pending), so
//!   VisiblePrintable currently collapses to Visible until that
//!   data-model wire-up.
//! - `placement_x` / `placement_y` translate the page CTM.
//! - `scaling_mode` applies a uniform scale on the page CTM.
//!
//! Deferred to later phases: gradients, dash arrays beyond a basic
//! pattern, masks, blend modes ≠ Normal, multi-tspan text, images,
//! live elements, CMYK, transparency, marks/bleed area, separations,
//! `auto_rotate`, `transverse`, tiling.

use crate::document::artboard::Artboard;
use crate::document::document::Document;
use crate::document::print_preferences::{
    MarksAndBleed, OutputMode, PrintLayers, ScalingMode,
};
use crate::geometry::element::*;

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

/// Convert a document to PDF bytes. The returned Vec<u8> is a valid
/// PDF 1.4 file: catalog → pages → page objects → content streams,
/// xref, trailer.
pub fn document_to_pdf(doc: &Document) -> Vec<u8> {
    // What the live copies are looked up in.
    let _copies = crate::document::id_index::install_paint_context(
        crate::document::id_index::rebuild_id_index(doc), crate::geometry::live::DEFAULT_PRECISION);
    let mut b = PdfBuilder::new();
    let pages = collect_pages(doc);
    let page_obj_ids = b.reserve_page_objs(pages.len());
    let pages_obj_id = b.next_id();
    let catalog_obj_id = b.next_id();

    b.write_header();

    let mut page_refs: Vec<usize> = Vec::with_capacity(pages.len());
    for (i, page) in pages.iter().enumerate() {
        let page_id = page_obj_ids[i];
        let content = build_page_content(doc, page);
        let content_id = b.write_content_stream(&content);
        b.write_page_obj(page_id, pages_obj_id, &page.media_box, content_id);
        page_refs.push(page_id);
    }

    b.write_pages_obj(pages_obj_id, &page_refs);
    b.write_catalog_obj(catalog_obj_id, pages_obj_id);
    b.write_xref_and_trailer(catalog_obj_id);
    b.into_bytes()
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
    let make_page = |src_x: f64, src_y: f64, src_w: f64, src_h: f64| Page {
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
        vec![make_page(x, y, w, h)]
    } else {
        doc.artboards
            .iter()
            .map(|ab| make_page(ab.x, ab.y, ab.width, ab.height))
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
            let mut p = clone_page(&page);
            p.separation_label = Some((*name).to_string());
            expanded.push(p);
        }
    }
    expanded
}

fn clone_page(p: &Page) -> Page {
    Page {
        media_box: p.media_box,
        trim_x_off: p.trim_x_off,
        trim_y_off: p.trim_y_off,
        src_x: p.src_x,
        src_y: p.src_y,
        src_w: p.src_w,
        src_h: p.src_h,
        separation_label: p.separation_label.clone(),
    }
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

// ── Content-stream builder for one page ───────────────────────

fn build_page_content(doc: &Document, page: &Page) -> String {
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

    // Artwork pass — pushed inside one save/restore so the y-flip
    // and source-rect translates don't leak into the marks pass.
    s.push_str("q\n");
    // Position artboard inside the bleed-extended page (Phase 2).
    if page.trim_x_off != 0.0 || page.trim_y_off != 0.0 {
        push_cm(&mut s, 1.0, 0.0, 0.0, 1.0, page.trim_x_off, page.trim_y_off);
    }
    // Y-flip plus a translate to put origin at (0, src_h).
    push_cm(&mut s, 1.0, 0.0, 0.0, -1.0, 0.0, page.src_h);
    if px != 0.0 || py != 0.0 {
        push_cm(&mut s, 1.0, 0.0, 0.0, 1.0, px, py);
    }
    if sx != 1.0 || sy != 1.0 {
        push_cm(&mut s, sx, 0.0, 0.0, sy, 0.0, 0.0);
    }
    if page.src_x != 0.0 || page.src_y != 0.0 {
        push_cm(&mut s, 1.0, 0.0, 0.0, 1.0, -page.src_x, -page.src_y);
    }

    for layer in &doc.layers {
        emit_element(&mut s, layer, &doc.print_preferences.print_layers);
    }
    s.push_str("Q\n");

    // Mark pass — runs in unmodified page space so positions are
    // straightforward and the y-flip from the artwork pass doesn't
    // confuse mark geometry. PRINT.md §Phase 2.
    emit_marks(&mut s, doc, page);
    // Separations label (PRINT.md §Phase 3): stamp the ink name on
    // the page so the printer / user can tell the channels apart.
    // Also runs in page space; placed just above the bottom-right
    // trim corner so it doesn't collide with the page-info string
    // at the bottom-left.
    if let Some(name) = &page.separation_label {
        emit_separation_label(&mut s, page, name);
    }
    s
}

/// Stamp the ink name in 6pt Helvetica at the bottom-right of the
/// trim rect. PDF strings are escaped so non-ASCII / special chars
/// don't corrupt the content stream.
fn emit_separation_label(s: &mut String, page: &Page, name: &str) {
    let label_x = page.trim_x_off + page.src_w - 80.0;
    let label_y = page.trim_y_off - 14.0;
    s.push_str("q\nBT\n/F1 6 Tf\n0 0 0 rg\n");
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
fn emit_marks(s: &mut String, doc: &Document, page: &Page) {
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
        emit_page_info(s, trim_x, trim_y, trim_w, m.mark_offset);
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
fn emit_page_info(s: &mut String, tx: f64, ty: f64, tw: f64, mark_offset: f64) {
    let _ = tw;
    let info_y = ty - mark_offset - 8.0;
    s.push_str("q\nBT\n/F1 6 Tf\n0 0 0 rg\n");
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

// ── Element walk and emit ─────────────────────────────────────

fn layer_passes_filter(layer: &LayerElem, filter: &PrintLayers) -> bool {
    match filter {
        PrintLayers::All => true,
        // VisiblePrintable would also gate on `Layer.print`; that
        // field is pending the LAYER_PRINT data wire-up, so for now
        // it's identical to Visible.
        PrintLayers::Visible | PrintLayers::VisiblePrintable => {
            layer.common.visibility != Visibility::Invisible
        }
    }
}

fn emit_element(out: &mut String, el: &Element, filter: &PrintLayers) {
    match el {
        Element::Layer(le) => {
            if !layer_passes_filter(le, filter) {
                return;
            }
            out.push_str("q\n");
            emit_common_transform(out, &le.common);
            for child in &le.children {
                emit_element(out, child, filter);
            }
            out.push_str("Q\n");
        }
        Element::Group(g) => {
            if g.common.visibility == Visibility::Invisible {
                return;
            }
            out.push_str("q\n");
            emit_common_transform(out, &g.common);
            for child in &g.children {
                emit_element(out, child, filter);
            }
            out.push_str("Q\n");
        }
        Element::Path(p) => emit_paint(out, &p.common, p.fill.as_ref(), p.stroke.as_ref(), |s| {
            emit_path_geom(s, &p.d);
        }),
        Element::Rect(r) => emit_paint(out, &r.common, r.fill.as_ref(), r.stroke.as_ref(), |s| {
            push_num(s, r.x);
            push_num(s, r.y);
            push_num(s, r.width);
            push_num(s, r.height);
            s.push_str("re\n");
        }),
        Element::Line(l) => emit_paint(out, &l.common, None, l.stroke.as_ref(), |s| {
            push_num(s, l.x1);
            push_num(s, l.y1);
            s.push_str("m\n");
            push_num(s, l.x2);
            push_num(s, l.y2);
            s.push_str("l\n");
        }),
        Element::Ellipse(e) => emit_paint(out, &e.common, e.fill.as_ref(), e.stroke.as_ref(), |s| {
            emit_circle(s, e.cx, e.cy, e.rx, e.ry);
        }),
        Element::Polyline(pl) => emit_paint(out, &pl.common, pl.fill.as_ref(), pl.stroke.as_ref(), |s| {
            emit_polyline(s, &pl.points, false);
        }),
        Element::Polygon(pg) => emit_paint(out, &pg.common, pg.fill.as_ref(), pg.stroke.as_ref(), |s| {
            emit_polyline(s, &pg.points, true);
        }),
        Element::Text(t) => emit_text(out, t),
        // A live copy prints what its original prints.
        Element::Live(crate::geometry::live::LiveVariant::Reference(r)) => {
            if r.common.visibility == Visibility::Invisible {
                return;
            }
            out.push_str("q\n");
            emit_common_transform(out, &r.common);
            crate::document::id_index::draw_original(r, |original| emit_element(out, original, filter));
            out.push_str("Q\n");
        }
        // Phase 1B deferral list: TextPath, the other live kinds (compound
        // shape, brushes etc evaluated geometry).
        Element::TextPath(_) | Element::Live(_) => {}
    }
}

fn emit_common_transform(out: &mut String, c: &CommonProps) {
    if let Some(t) = &c.transform {
        push_cm(out, t.a, t.b, t.c, t.d, t.e, t.f);
    }
}

/// Emit a paint sequence: set fill/stroke colors, push the geometry
/// generator, then emit the appropriate paint operator.
fn emit_paint<F: FnOnce(&mut String)>(
    out: &mut String,
    c: &CommonProps,
    fill: Option<&Fill>,
    stroke: Option<&Stroke>,
    geom: F,
) {
    if c.visibility == Visibility::Invisible {
        return;
    }
    if fill.is_none() && stroke.is_none() {
        return;
    }
    out.push_str("q\n");
    emit_common_transform(out, c);
    if let Some(f) = fill {
        let (r, g, b) = color_rgb(&f.color);
        push_num(out, r);
        push_num(out, g);
        push_num(out, b);
        out.push_str("rg\n");
    }
    if let Some(s) = stroke {
        let (r, g, b) = color_rgb(&s.color);
        push_num(out, r);
        push_num(out, g);
        push_num(out, b);
        out.push_str("RG\n");
        push_num(out, s.width);
        out.push_str("w\n");
        emit_stroke_style(out, s);
    }
    geom(out);
    let op = match (fill.is_some(), stroke.is_some()) {
        (true, true) => "B\n",
        (true, false) => "f\n",
        (false, true) => "S\n",
        _ => "n\n",
    };
    out.push_str(op);
    out.push_str("Q\n");
}

/// The stroke's cap, join, miter limit and dash (PDF 1.7 §8.4.3), each
/// written ONLY when it differs from PDF's own default (butt, miter, 10,
/// solid), so a default stroke's bytes are unchanged. The dash lengths are
/// already in pt, like the width.
fn emit_stroke_style(out: &mut String, s: &Stroke) {
    use crate::geometry::element::{LineCap, LineJoin};
    match s.linecap {
        LineCap::Butt => {}
        LineCap::Round => out.push_str("1 J\n"),
        LineCap::Square => out.push_str("2 J\n"),
    }
    match s.linejoin {
        LineJoin::Miter => {}
        LineJoin::Round => out.push_str("1 j\n"),
        LineJoin::Bevel => out.push_str("2 j\n"),
    }
    if s.miter_limit != 10.0 {
        push_num(out, s.miter_limit);
        out.push_str("M\n");
    }
    let n = s.dash_len as usize;
    if n > 0 {
        out.push('[');
        let parts: Vec<String> = s.dash_pattern[..n].iter().map(|v| {
            let mut t = String::new();
            push_num(&mut t, *v);
            t.trim_end().to_string()
        }).collect();
        out.push_str(&parts.join(" "));
        out.push_str("] 0 d\n");
    }
}

fn emit_path_geom(out: &mut String, commands: &[PathCommand]) {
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
                // Phase 1B deferral: emit a straight line to the
                // endpoint as a degenerate fallback. Real arc
                // flattening lives with the arc-extrema gap backlog
                // item.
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

fn emit_polyline(out: &mut String, points: &[(f64, f64)], close: bool) {
    if points.is_empty() {
        return;
    }
    push_num(out, points[0].0);
    push_num(out, points[0].1);
    out.push_str("m\n");
    for p in &points[1..] {
        push_num(out, p.0);
        push_num(out, p.1);
        out.push_str("l\n");
    }
    if close {
        out.push_str("h\n");
    }
}

fn emit_text(out: &mut String, t: &TextElem) {
    if t.common.visibility == Visibility::Invisible {
        return;
    }
    let s: String = t.tspans.iter().map(|sp| sp.content.as_str()).collect();
    if s.is_empty() {
        return;
    }
    let (r, g, b) = t
        .fill
        .as_ref()
        .map(|f| color_rgb(&f.color))
        .unwrap_or((0.0, 0.0, 0.0));
    out.push_str("q\n");
    emit_common_transform(out, &t.common);
    push_num(out, r);
    push_num(out, g);
    push_num(out, b);
    out.push_str("rg\n");
    out.push_str("BT\n");
    let size = t.font_size.max(1.0);
    out.push_str(pdf_face_key(&t.font_weight, &t.font_style));
    out.push(' ');
    push_num(out, size);
    out.push_str("Tf\n");
    // ONE `Tm` carries both the position and the local Y re-flip (so glyphs
    // read upright under the page-CTM flip). `Tm` REPLACES the text matrix
    // (PDF 1.7 §9.4.2), so the earlier `x y Td` followed by
    // `1 0 0 -1 0 0 Tm` discarded the position and every label landed at
    // the origin. The origin is the BASELINE: the model's `y` is the top of
    // the line box, and the baseline is `y + 0.8 * font_size`, the same law
    // the SVG writer uses (`svg_y` in `svg.rs`).
    // The anchor moves the line's start left of `x` by `anchor_shift` of its
    // width, measured exactly as the bounds measure it, so the shown text and
    // the selection box agree. (This exporter shows the content as one line.)
    let dx = if t.text_anchor.is_empty() {
        0.0
    } else {
        t.anchor_shift(crate::text_measure::face_measurer(&crate::algorithms::text_runs::element_face(t))(&s))
    };
    out.push_str("1 0 0 -1 ");
    push_num(out, t.x + dx);
    push_num(out, t.y + t.font_size * 0.8);
    out.push_str("Tm\n");

    out.push('(');
    out.push_str(&pdf_escape(&s));
    out.push_str(") Tj\n");
    out.push_str("ET\n");
    out.push_str("Q\n");
}

/// The page-resource key of the standard face for a weight and style:
/// `/F1` Helvetica, `/F2` Bold, `/F3` Oblique, `/F4` BoldOblique (declared on
/// every page). Bold is `bold`, `bolder` or a numeric weight of 600 or more,
/// the CSS threshold; italic is `italic` or `oblique`.
fn pdf_face_key(weight: &str, style: &str) -> &'static str {
    let w = weight.trim();
    let bold = w == "bold" || w == "bolder" || w.parse::<f64>().is_ok_and(|n| n >= 600.0);
    let italic = matches!(style.trim(), "italic" | "oblique");
    match (bold, italic) {
        (false, false) => "/F1",
        (true, false) => "/F2",
        (false, true) => "/F3",
        (true, true) => "/F4",
    }
}

fn pdf_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 32 || (c as u32) > 126 => {
                // Phase 1B: replace non-ASCII with '?' rather than
                // emit a CJK-capable font; full Unicode support waits
                // on font embedding (Phase 4: Graphics tab).
                out.push('?');
            }
            c => out.push(c),
        }
    }
    out
}

fn color_rgb(c: &Color) -> (f64, f64, f64) {
    match c {
        Color::Rgb { r, g, b, .. } => (*r, *g, *b),
        Color::Hsb { .. } | Color::Cmyk { .. } => (0.0, 0.0, 0.0),
    }
}

fn push_num(s: &mut String, n: f64) {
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

fn push_cm(s: &mut String, a: f64, b: f64, c: f64, d: f64, e: f64, f: f64) {
    push_num(s, a);
    push_num(s, b);
    push_num(s, c);
    push_num(s, d);
    push_num(s, e);
    push_num(s, f);
    s.push_str("cm\n");
}

// ── PDF object table builder ──────────────────────────────────

struct PdfBuilder {
    bytes: Vec<u8>,
    /// `offsets[id - 1]` = byte offset of obj `id`. Reserved IDs
    /// have `None` until written.
    offsets: Vec<Option<usize>>,
    next: usize, // next free obj id
}

impl PdfBuilder {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            offsets: Vec::new(),
            next: 1,
        }
    }

    fn next_id(&mut self) -> usize {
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

    fn write_content_stream(&mut self, content: &str) -> usize {
        let id = self.next_id();
        self.record_offset(id);
        let header = format!("{} 0 obj\n<< /Length {} >>\nstream\n", id, content.len());
        self.bytes.extend_from_slice(header.as_bytes());
        self.bytes.extend_from_slice(content.as_bytes());
        self.bytes.extend_from_slice(b"\nendstream\nendobj\n");
        id
    }

    fn write_page_obj(
        &mut self,
        id: usize,
        parent: usize,
        media_box: &[f64; 4],
        contents: usize,
    ) {
        self.record_offset(id);
        let body = format!(
            "{} 0 obj\n<< /Type /Page /Parent {} 0 R /MediaBox [{} {} {} {}] /Contents {} 0 R /Resources << /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> /F2 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >> /F3 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Oblique >> /F4 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica-BoldOblique >> >> >> >>\nendobj\n",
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

    fn into_bytes(self) -> Vec<u8> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::artboard::Artboard;
    use crate::document::print_preferences::PrintLayers;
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
            color: None,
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

    /// PINS A DEFERRAL, and records the divergence sitting next to it.
    ///
    /// An SVG arc exports as a straight `l` to the endpoint — the Phase 1B
    /// arc-as-line fallback. **JasSwift's PDF export does the same** (`Pdf.swift`,
    /// same deferral, same comment), so the two ports AGREE here and this test
    /// is a pin, not a bug report.
    ///
    /// What it is really here to record is where they stop agreeing. On SCREEN:
    ///
    /// ```text
    ///                       arc on canvas          arc in exported PDF
    ///   jas_dioxus          straight line          straight line
    ///   JasSwift            a real arc             straight line
    /// ```
    ///
    /// Rust flattens arcs everywhere — `canvas/render.rs:723`,
    /// `painter/canvas2d.rs:130`, and here — and has no arc→bezier conversion
    /// anywhere in the crate. JasSwift's canvas has one:
    /// `CanvasSubwindow.swift::arcToBeziers`, W3C SVG F.6, on the real drawing
    /// path. So the same document draws a chord in one port and a curve in the
    /// other, and JasSwift additionally shows a curve it will not export.
    ///
    /// Nothing catches either half. `test_fixtures/svg/path_all_commands.svg`
    /// HAS an arc and is consumed only by the SVG-parse and binary round-trip
    /// checks, both structural. And `RecordingPainter` stores path commands
    /// verbatim, so both ports emit an IDENTICAL display list and diverge only
    /// when each painter consumes it — below the level the house defined
    /// painter equivalence at.
    ///
    /// Arcs are reachable by the commonest route there is: `svg.rs:1828`/`:1842`
    /// emit `ArcTo` for `A` and `a`, so every rounded shape from any mainstream
    /// tool arrives as one.
    ///
    /// This asserts today's behaviour rather than the correct one, because
    /// making Rust draw real arcs moves goldens across the shipping port and is
    /// a ruling. When that lands, this test is what reds.
    #[test]
    fn an_arc_exports_as_a_straight_line_and_the_ports_only_agree_here() {
        let mut out = String::new();
        emit_path_geom(&mut out, &[
            PathCommand::MoveTo { x: 0.0, y: 0.0 },
            PathCommand::ArcTo {
                rx: 10.0, ry: 10.0, x_rotation: 0.0,
                large_arc: false, sweep: true, x: 20.0, y: 0.0,
            },
        ]);

        // A line operator to the endpoint, and NOT a curve operator: an arc
        // that emitted `c` would mean the deferral had been paid.
        assert!(out.contains(" l\n") || out.ends_with("l\n"),
                "expected a straight-line operator for the arc, got: {out:?}");
        assert!(!out.contains("c\n"),
                "a curve operator means arcs are no longer flattened -- the \
                 deferral has been paid and this pin should be replaced by a \
                 real arc assertion: {out:?}");

        // The endpoint is the only part of the arc that survives. Every other
        // parameter -- both radii, rotation, large-arc and sweep -- is dropped,
        // which is why the fallback is a CHORD and not an approximation.
        assert!(out.contains("20") && out.contains('0'),
                "the endpoint must survive even though the curvature does not: {out:?}");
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
        let bytes = document_to_pdf(&doc);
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
        let cases = [
            ("", "/F1", "Helvetica"),
            (r#"font-weight="bold""#, "/F2", "Helvetica-Bold"),
            (r#"font-weight="700""#, "/F2", "Helvetica-Bold"),
            (r#"font-style="italic""#, "/F3", "Helvetica-Oblique"),
            (r#"font-weight="bold" font-style="oblique""#, "/F4", "Helvetica-BoldOblique"),
        ];
        for (attrs, key, face) in cases {
            let svg = format!(r#"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width="400" height="400"><text x="10" y="20" font-size="12" {attrs}>FACE</text></svg>"#);
            let s = String::from_utf8_lossy(&document_to_pdf(&crate::geometry::svg::svg_to_document(&svg))).to_string();
            let tj = s.find("(FACE) Tj").expect("shown");
            let bt = s[..tj].rfind("BT\n").expect("its BT");
            assert!(s[bt..tj].contains(&format!("{key} ")), "`{attrs}` shown with the wrong face:\n{}", &s[bt..tj]);
            assert!(s.contains(&format!("{key} << /Type /Font /Subtype /Type1 /BaseFont /{face} >>")),
                "`{key}` is not declared as {face}");
        }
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

    /// A default stroke writes none of them, so every export made before
    /// this arm is byte-identical.
    #[test]
    fn a_default_stroke_writes_no_style_operators() {
        let b = stroked_block(r##"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><line x1="0" y1="0" x2="80" y2="0" stroke="#000000" stroke-width="4"/></svg>"##);
        for op in [" d\n", " J\n", " j\n", " M\n"] {
            assert!(!b.contains(op), "default stroke wrote `{}`:\n{b}", op.trim());
        }
    }

    /// An anchored point text is shown with its line's left edge where the
    /// anchor puts it: the same left edge its bounds report, since both read
    /// `anchor_shift` over the same measurer.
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
            let (_, _, w, _) = Element::Text(t.clone()).bounds();
            assert!(w > 1.0, "measured width {w}");
            let s = String::from_utf8_lossy(&document_to_pdf(&doc)).to_string();
            let m = text_matrix_at(&s, "HELLO");
            let want = 120.0 * 72.0 / 96.0 - k * w;
            assert!((m[4] - want).abs() < 1e-3, "{anchor}: origin x {} != {want}", m[4]);
        }
    }
}

