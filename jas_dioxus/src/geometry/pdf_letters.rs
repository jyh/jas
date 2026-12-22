//! The fonts in an exported PDF (PRINT.md, Letters): which faces the runs of the
//! drawing are printed in, the letters each page uses of them, and the objects that
//! hold them, written once for the whole file.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use crate::geometry::font_file::FontFile;
use crate::geometry::pdf::PdfBuilder;
use crate::painter::{Brush, Rect};

/// A face of the drawing, as a page prints in it. A platform that has no bold or no
/// slanted letters of a family makes them of the plain ones, and so does the page.
#[derive(Clone, Debug)]
pub struct PrintedFace {
    pub file: Rc<FontFile>,
    /// How much wider each line of a letter is made, as a part of the size.
    pub thicker: f64,
    /// How far a letter leans for each unit up.
    pub slant: f64,
    /// The letters it stands in for another face with. None for all it has.
    pub only: Option<BTreeSet<char>>,
}

impl PrintedFace {
    /// The glyph it prints a letter with, if it does.
    pub fn glyph(&self, c: char) -> Option<u16> {
        self.file.glyph(c).filter(|_| !needs_its_neighbours(c) && self.only.as_ref().is_none_or(|o| o.contains(&c)))
    }
}

/// The faces of a run's font, `<style> <weight> <family>`: each letter is printed in
/// the first that has it, and one that none has in a face every reader has.
pub type Faces = Rc<dyn Fn(&str) -> Vec<PrintedFace>>;

/// A text run that cannot be held as letters on the page (complex scripts that depend
/// on neighbours, colour emoji, or missing glyphs) handed to a rasterizer (e.g. a
/// browser canvas at 288 dpi) to be placed on the page as an image.
pub struct RasterRun<'a> {
    pub font: &'a str,
    pub size: f64,
    pub text: &'a str,
    pub letter_spacing: f64,
    pub x: f64,
    pub y: f64,
    pub brush: &'a Brush,
    /// Pixels per local user unit (4.0 × page scale = 288 dpi on the PDF page).
    pub scale: f64,
}

/// A rasterized text run ready to embed as an RGB + SMask PDF Image XObject.
#[derive(Clone, Debug)]
pub struct RunPicture {
    /// Tight inked bounding box in local user space (y-down, same space as `x`, `y`).
    pub rect: Rect,
    /// Advance width of the run in local user space (for sizing the invisible `3 Tr` text).
    pub advance: f64,
    pub width: u32,
    pub height: u32,
    /// Unpremultiplied 8-bit RGB bytes (`width * height * 3`).
    pub rgb: Vec<u8>,
    /// 8-bit alpha channel bytes (`width * height`).
    pub alpha: Vec<u8>,
}

/// Rasterizer for runs a page cannot hold as letters (row 612, web canvas at 288 dpi).
pub type Pictures = Rc<dyn Fn(&RasterRun<'_>) -> Option<RunPicture>>;

/// A font of the file: its object, and what has been written in it.
struct Held {
    object: usize,
    file: Rc<FontFile>,
    letters: BTreeMap<u16, String>,
}

/// Synthetic empty-glyph Type0 font used ONLY for invisible (`3 Tr`) searchable text
/// laid over rasterized runs so arbitrary Unicode (RTL, Indic, emoji) is found by search.
struct HiddenFont {
    object: usize,
    cids: BTreeMap<char, u16>,
    chars: Vec<char>,
}

#[derive(Default)]
pub(super) struct Letters {
    /// Where the faces come from; without one the file holds no font.
    pub faces: Option<Faces>,
    /// Rasterizer for runs the page cannot hold as letters (web 288-dpi canvas fallback).
    pub pictures: Option<Pictures>,
    /// Each font is held whole.
    pub whole: bool,
    /// What each font of the drawing was asked to write.
    pub asked: BTreeMap<String, BTreeSet<char>>,
    given: HashMap<String, Vec<PrintedFace>>,
    held: Vec<Held>,
    hidden: Option<HiddenFont>,
}

impl Letters {
    /// The faces a run is printed in.
    pub fn of(&mut self, font: &str, text: &str) -> Vec<PrintedFace> {
        self.asked.entry(font.to_string()).or_default().extend(text.chars());
        let Some(faces) = &self.faces else { return vec![] };
        self.given.entry(font.to_string()).or_insert_with(|| faces(font)).clone()
    }
}

/// Whether a letter is drawn as its neighbours and the way of its line have it, which
/// is more than a font's list of letters says: from right to left (Hebrew, Arabic and
/// those beside them), or joined and put in another order (the scripts of India,
/// Tibet, Burma, Cambodia and Mongolia).
fn needs_its_neighbours(c: char) -> bool {
    matches!(c as u32, 0x590..=0xdff | 0xf00..=0x109f | 0x1780..=0x18af | 0xfb1d..=0xfdff | 0xfe70..=0xfefe | 0x10800..=0x11fff)
}

impl PdfBuilder {
    /// The font's object and the number by which it calls the glyph of `text`.
    pub(super) fn letter(&mut self, file: &Rc<FontFile>, glyph: u16, text: &str) -> (usize, u16) {
        let held = &mut self.letters.held;
        let i = held.iter().position(|h| Rc::ptr_eq(&h.file, file) || h.file == *file).unwrap_or(held.len());
        if i == self.letters.held.len() {
            let object = self.next_id();
            self.letters.held.push(Held { object, file: file.clone(), letters: BTreeMap::new() });
        }
        let held = &mut self.letters.held[i];
        // One glyph may draw several letters, a space and one that does not break: the first is the plain one.
        held.letters
            .entry(glyph)
            .and_modify(|was| {
                if text < was.as_str() {
                    *was = text.to_string();
                }
            })
            .or_insert_with(|| text.to_string());
        (held.object, file.code(glyph))
    }

    /// The font object and CID in the synthetic invisible (`3 Tr`) Unicode font.
    pub(super) fn hidden_letter(&mut self, c: char) -> (usize, u16) {
        if self.letters.hidden.is_none() {
            let object = self.next_id();
            self.letters.hidden = Some(HiddenFont { object, cids: BTreeMap::new(), chars: Vec::new() });
        }
        let h = self.letters.hidden.as_mut().expect("just initialized");
        let cid = *h.cids.entry(c).or_insert_with(|| {
            h.chars.push(c);
            h.chars.len() as u16
        });
        (h.object, cid)
    }

    /// The fonts' own objects, once every page is written.
    pub(super) fn write_fonts(&mut self) {
        for Held { object, file, letters } in std::mem::take(&mut self.letters.held) {
            let used: BTreeSet<u16> = letters.keys().copied().collect();
            let whole = self.letters.whole;
            // A font that is a part of one says so, by six letters that tell two parts apart.
            let mut part = used.iter().fold(0xcbf29ce484222325u64, |h, g| (h ^ *g as u64).wrapping_mul(0x100000001b3));
            let tag: String = (0..6).map(|_| { let c = b'A' + (part % 26) as u8; part /= 26; c as char }).collect();
            let name = if whole { file.name() } else { format!("{tag}+{}", file.name()) };
            let bytes = file.cut((!whole).then_some(&used));
            let (kind, key, of) = if file.is_cff() { (0, "FontFile3", "/Subtype /CIDFontType0C".to_string()) } else { (2, "FontFile2", format!("/Length1 {}", bytes.len())) };
            let held = self.write_packed(&of, &bytes);
            let says = self.write_dict(&format!("<< /Type /FontDescriptor /FontName /{name} {} /{key} {held} 0 R >>", file.description()));
            let mut codes: Vec<(u16, u16, String)> = letters.iter().map(|(g, s)| (file.code(*g), *g, s.clone())).collect();
            codes.sort();
            let widths: String = codes.iter().map(|(code, g, _)| format!("{code} [{:.0}] ", file.advance(*g))).collect();
            let map = if kind == 2 { " /CIDToGIDMap /Identity" } else { "" };
            let glyphs = self.write_dict(&format!("<< /Type /Font /Subtype /CIDFontType{kind} /BaseFont /{name} /CIDSystemInfo << /Registry (jas) /Ordering (Identity) /Supplement 0 >> \
                /FontDescriptor {says} 0 R /DW 0 /W [{}]{map} >>", widths.trim_end()));
            let reads = self.write_packed("", as_text(&codes).as_bytes());
            self.write_dict_as(object, &format!("<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H /DescendantFonts [{glyphs} 0 R] /ToUnicode {reads} 0 R >>"));
        }
        if let Some(HiddenFont { object, chars, .. }) = self.letters.hidden.take() {
            let num_glyphs = (chars.len() + 1).min(u16::MAX as usize) as u16;
            let bytes = empty_ttf(num_glyphs);
            let name = "JASHID+JasHidden";
            let held = self.write_packed(&format!("/Length1 {}", bytes.len()), &bytes);
            let says = self.write_dict(&format!(
                "<< /Type /FontDescriptor /FontName /{name} /Flags 4 /FontBBox [0 -200 1000 800] /ItalicAngle 0 /Ascent 800 /Descent -200 /CapHeight 700 /StemV 80 /FontFile2 {held} 0 R >>"
            ));
            let codes: Vec<(u16, u16, String)> = chars.iter().enumerate().map(|(i, c)| {
                let cid = (i + 1) as u16;
                (cid, cid, c.to_string())
            }).collect();
            let glyphs = self.write_dict(&format!(
                "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{name} /CIDSystemInfo << /Registry (jas) /Ordering (Identity) /Supplement 0 >> \
                /FontDescriptor {says} 0 R /DW 500 /CIDToGIDMap /Identity >>"
            ));
            let reads = self.write_packed("", as_text(&codes).as_bytes());
            self.write_dict_as(object, &format!(
                "<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H /DescendantFonts [{glyphs} 0 R] /ToUnicode {reads} 0 R >>"
            ));
        }
    }
}

/// Whether `c` is a strong right-to-left letter (Hebrew, Arabic, Syriac, Thaana, NKo, etc.).
fn is_rtl_letter(c: char) -> bool {
    matches!(
        c as u32,
        0x0590..=0x05FF
            | 0x0600..=0x08FF
            | 0xFB1D..=0xFDFF
            | 0xFE70..=0xFEFF
            | 0x10800..=0x10FFF
            | 0x1E800..=0x1EFFF
    )
}

/// Whether `c` is neutral or transparent inside an RTL span (spaces, combining marks, common punctuation).
fn is_rtl_neutral(c: char) -> bool {
    c.is_whitespace()
        || matches!(c, '-' | ',' | '.' | '!' | '?' | ':' | ';' | '(' | ')' | '/' | '\u{00A0}')
        || matches!(
            c as u32,
            0x0591..=0x05C7 | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06ED | 0x200C..=0x200F
        )
}

/// Order `text` visually left-to-right for PDF `/ToUnicode` emission: maximal RTL
/// spans (strong RTL letters plus any spaces/marks between them) are reversed so that
/// PDF text extractors (`pdftotext`, Quartz `PDFKit`, PDFium) reconstruct the exact
/// logical words when they apply BiDi reordering.
pub(super) fn visual_ltr(text: &str) -> Vec<char> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        if is_rtl_letter(chars[i]) {
            let mut j = i + 1;
            let mut last_rtl = i;
            while j < chars.len() && (is_rtl_letter(chars[j]) || is_rtl_neutral(chars[j])) {
                if is_rtl_letter(chars[j]) {
                    last_rtl = j;
                }
                j += 1;
            }
            // Keep any trailing non-spacing marks on the last RTL letter inside the span.
            let mut end = last_rtl + 1;
            while end < chars.len() && !chars[end].is_whitespace() && is_rtl_neutral(chars[end]) {
                end += 1;
            }
            out.extend(chars[i..end].iter().rev().copied());
            i = end;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Minimal valid TrueType font with `num_glyphs` empty glyphs (for invisible `3 Tr`
/// searchable text overlays). Compresses to ~130 bytes under FlateDecode.
pub(super) fn empty_ttf(num_glyphs: u16) -> Vec<u8> {
    let n_glyphs = num_glyphs.max(1);
    let pad4 = |v: &mut Vec<u8>| while !v.len().is_multiple_of(4) { v.push(0); };
    let checksum = |b: &[u8]| -> u32 {
        let mut sum = 0u32;
        for chunk in b.chunks(4) {
            let mut buf = [0u8; 4];
            buf[..chunk.len()].copy_from_slice(chunk);
            sum = sum.wrapping_add(u32::from_be_bytes(buf));
        }
        sum
    };

    let mut head = [0u8; 54];
    head[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    head[4..8].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    head[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes()); // magicNumber
    head[18..20].copy_from_slice(&1000u16.to_be_bytes()); // unitsPerEm
    head[40..42].copy_from_slice(&1000i16.to_be_bytes()); // xMax
    head[42..44].copy_from_slice(&1000i16.to_be_bytes()); // yMax
    head[46..48].copy_from_slice(&8u16.to_be_bytes()); // lowestRecPPEM
    head[48..50].copy_from_slice(&2i16.to_be_bytes()); // fontDirectionHint

    let mut hhea = [0u8; 36];
    hhea[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    hhea[4..6].copy_from_slice(&800i16.to_be_bytes()); // ascent
    hhea[6..8].copy_from_slice(&(-200i16).to_be_bytes()); // descent
    hhea[10..12].copy_from_slice(&1000u16.to_be_bytes()); // advanceWidthMax
    hhea[18..20].copy_from_slice(&1i16.to_be_bytes()); // caretSlopeRise
    hhea[34..36].copy_from_slice(&1u16.to_be_bytes()); // numberOfHMetrics

    let mut maxp = [0u8; 32];
    maxp[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    maxp[4..6].copy_from_slice(&n_glyphs.to_be_bytes());

    let mut hmtx = vec![0u8; 4 + (n_glyphs as usize - 1) * 2];
    hmtx[0..2].copy_from_slice(&500u16.to_be_bytes());

    let loca = vec![0u8; (n_glyphs as usize + 1) * 2];
    let glyf = vec![0u8; 4];

    let mut post = [0u8; 32];
    post[0..4].copy_from_slice(&0x0003_0000u32.to_be_bytes());
    post[8..10].copy_from_slice(&(-100i16).to_be_bytes());
    post[10..12].copy_from_slice(&50i16.to_be_bytes());

    let name = [0u8, 0, 0, 0, 0, 6];

    let mut os2 = [0u8; 86];
    os2[0..2].copy_from_slice(&1u16.to_be_bytes());
    os2[4..6].copy_from_slice(&400u16.to_be_bytes());
    os2[6..8].copy_from_slice(&5u16.to_be_bytes());
    os2[68..70].copy_from_slice(&800i16.to_be_bytes());
    os2[70..72].copy_from_slice(&(-200i16).to_be_bytes());

    let tables: [([u8; 4], &[u8]); 9] = [
        (*b"OS/2", &os2),
        (*b"glyf", &glyf),
        (*b"head", &head),
        (*b"hhea", &hhea),
        (*b"hmtx", &hmtx),
        (*b"loca", &loca),
        (*b"maxp", &maxp),
        (*b"name", &name),
        (*b"post", &post),
    ];

    let num_tables = tables.len() as u16;
    let entry_selector = 3u16; // floor(log2(9)) = 3
    let search_range = (1u16 << entry_selector) * 16;
    let range_shift = num_tables * 16 - search_range;

    let mut out = Vec::with_capacity(512);
    out.extend_from_slice(&0x0001_0000u32.to_be_bytes());
    out.extend_from_slice(&num_tables.to_be_bytes());
    out.extend_from_slice(&search_range.to_be_bytes());
    out.extend_from_slice(&entry_selector.to_be_bytes());
    out.extend_from_slice(&range_shift.to_be_bytes());

    let mut offset = 12usize + 16 * tables.len();
    let mut head_off = 0usize;
    let mut body = Vec::with_capacity(384);
    for (tag, raw) in tables {
        if &tag == b"head" {
            head_off = offset;
        }
        out.extend_from_slice(&tag);
        out.extend_from_slice(&checksum(raw).to_be_bytes());
        out.extend_from_slice(&(offset as u32).to_be_bytes());
        out.extend_from_slice(&(raw.len() as u32).to_be_bytes());
        let start = body.len();
        body.extend_from_slice(raw);
        pad4(&mut body);
        offset += body.len() - start;
    }
    out.extend_from_slice(&body);
    let adj = 0xB1B0_AFBAu32.wrapping_sub(checksum(&out));
    out[head_off + 8..head_off + 12].copy_from_slice(&adj.to_be_bytes());
    out
}

/// Web Canvas2D 288-dpi rasterizer for runs the PDF page cannot hold as letters (row 612).
#[cfg(all(target_arch = "wasm32", feature = "web"))]
pub(crate) fn canvas_pictures() -> Pictures {
    use wasm_bindgen::{JsCast, JsValue};

    Rc::new(|run: &RasterRun<'_>| -> Option<RunPicture> {
        let doc = web_sys::window()?.document()?;
        let canvas: web_sys::HtmlCanvasElement = doc.create_element("canvas").ok()?.dyn_into().ok()?;
        let ctx: web_sys::CanvasRenderingContext2d = canvas.get_context("2d").ok()??.dyn_into().ok()?;
        let [style, weight, family] = crate::geometry::pdf_faces::parts(run.font);
        let css_font = crate::text_measure::font_string(style, weight, run.size, family);
        let set_spacing = |c: &web_sys::CanvasRenderingContext2d, spacing: f64| {
            if spacing != 0.0 {
                let _ = js_sys::Reflect::set(c.as_ref(), &"letterSpacing".into(), &format!("{spacing}px").into());
            }
        };

        ctx.set_font(&css_font);
        set_spacing(&ctx, run.letter_spacing);
        let metrics = ctx.measure_text(run.text).ok()?;
        let advance = metrics.width().max(0.0);
        let metric_f64 = |key: &str| -> f64 {
            js_sys::Reflect::get(metrics.as_ref(), &JsValue::from_str(key))
                .ok()
                .and_then(|v| v.as_f64())
                .filter(|v| v.is_finite())
                .unwrap_or(0.0)
        };
        let pad = (run.size * 0.25).max(3.0);
        let left_ext = metric_f64("actualBoundingBoxLeft").max(0.0) + pad;
        let right_ext = metric_f64("actualBoundingBoxRight").max(advance) + pad;
        let ascent = metric_f64("actualBoundingBoxAscent").max(run.size * 1.1) + pad;
        let descent = metric_f64("actualBoundingBoxDescent").max(run.size * 0.4) + pad;

        let max_dim = 4096.0;
        let raw_w = (left_ext + right_ext) * run.scale;
        let raw_h = (ascent + descent) * run.scale;
        let shrink = (max_dim / raw_w.max(1.0)).min(max_dim / raw_h.max(1.0)).min(1.0);
        let scale = run.scale * shrink;

        let ox = (left_ext * scale).ceil();
        let oy = (ascent * scale).ceil();
        let w_px = (ox + (right_ext * scale).ceil()).clamp(1.0, max_dim) as u32;
        let h_px = (oy + (descent * scale).ceil()).clamp(1.0, max_dim) as u32;

        canvas.set_width(w_px);
        canvas.set_height(h_px);
        let _ = ctx.scale(scale, scale);
        ctx.set_font(&css_font);
        set_spacing(&ctx, run.letter_spacing);

        let draw_x = ox / scale;
        let draw_y = oy / scale;
        fn apply_brush(ctx: &web_sys::CanvasRenderingContext2d, brush: &Brush, dx: f64, dy: f64) {
            match brush {
                Brush::Solid(c) => {
                    let (r, g, b, _) = c.to_rgba();
                    ctx.set_fill_style_str(&format!(
                        "rgb({},{},{})",
                        (r * 255.0).round().clamp(0.0, 255.0) as u8,
                        (g * 255.0).round().clamp(0.0, 255.0) as u8,
                        (b * 255.0).round().clamp(0.0, 255.0) as u8,
                    ));
                }
                Brush::Linear(g) => {
                    let cg = ctx.create_linear_gradient(g.x0 + dx, g.y0 + dy, g.x1 + dx, g.y1 + dy);
                    for s in &g.stops {
                        let (r, gr, b, a) = s.color.to_rgba();
                        let _ = cg.add_color_stop(
                            s.offset as f32,
                            &format!("rgba({},{},{},{})", (r * 255.0).round() as u8, (gr * 255.0).round() as u8, (b * 255.0).round() as u8, a),
                        );
                    }
                    ctx.set_fill_style_canvas_gradient(&cg);
                }
                Brush::Radial(g) => {
                    if let Ok(cg) = ctx.create_radial_gradient(g.x0 + dx, g.y0 + dy, g.r0, g.x1 + dx, g.y1 + dy, g.r1) {
                        for s in &g.stops {
                            let (r, gr, b, a) = s.color.to_rgba();
                            let _ = cg.add_color_stop(
                                s.offset as f32,
                                &format!("rgba({},{},{},{})", (r * 255.0).round() as u8, (gr * 255.0).round() as u8, (b * 255.0).round() as u8, a),
                            );
                        }
                        ctx.set_fill_style_canvas_gradient(&cg);
                    } else {
                        ctx.set_fill_style_str("rgb(0,0,0)");
                    }
                }
                Brush::Again(a) => apply_brush(ctx, &a.said(), dx, dy),
            }
        }
        apply_brush(&ctx, run.brush, draw_x - run.x, draw_y - run.y);
        ctx.fill_text(run.text, draw_x, draw_y).ok()?;
        let data = ctx.get_image_data(0.0, 0.0, w_px as f64, h_px as f64).ok()?.data().0;

        // Tight-crop to non-transparent pixels (with 1px safety border).
        let (w_u, h_u) = (w_px as usize, h_px as usize);
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (w_u, h_u, 0usize, 0usize);
        for py in 0..h_u {
            let row = py * w_u * 4;
            for px in 0..w_u {
                if data[row + px * 4 + 3] > 0 {
                    min_x = min_x.min(px);
                    min_y = min_y.min(py);
                    max_x = max_x.max(px + 1);
                    max_y = max_y.max(py + 1);
                }
            }
        }
        if min_x >= max_x || min_y >= max_y {
            return Some(RunPicture {
                rect: Rect { x: run.x, y: run.y - run.size, w: 0.0, h: 0.0 },
                advance,
                width: 0,
                height: 0,
                rgb: Vec::new(),
                alpha: Vec::new(),
            });
        }
        let x0 = min_x.saturating_sub(1);
        let y0 = min_y.saturating_sub(1);
        let x1 = (max_x + 1).min(w_u);
        let y1 = (max_y + 1).min(h_u);
        let (cw, ch) = (x1 - x0, y1 - y0);
        let mut rgb = Vec::with_capacity(cw * ch * 3);
        let mut alpha = Vec::with_capacity(cw * ch);
        for py in y0..y1 {
            let row = py * w_u * 4;
            for px in x0..x1 {
                let off = row + px * 4;
                rgb.extend_from_slice(&data[off..off + 3]);
                alpha.push(data[off + 3]);
            }
        }
        Some(RunPicture {
            rect: Rect {
                x: run.x + (x0 as f64 - ox) / scale,
                y: run.y + (y0 as f64 - oy) / scale,
                w: cw as f64 / scale,
                h: ch as f64 / scale,
            },
            advance,
            width: cw as u32,
            height: ch as u32,
            rgb,
            alpha,
        })
    })
}

/// What each number says, so that a reader can search the page and copy from it.
fn as_text(codes: &[(u16, u16, String)]) -> String {
    let mut out = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CMapName /jas-letters def\n/CMapType 2 def\n\
        1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");
    // A hundred at a time, as the format has it.
    for some in codes.chunks(100) {
        out += &format!("{} beginbfchar\n", some.len());
        for (code, _, s) in some {
            let text: String = s.encode_utf16().map(|u| format!("{u:04X}")).collect();
            out += &format!("<{code:04X}> <{text}>\n");
        }
        out += "endbfchar\n";
    }
    out + "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::font_file::boxes;

    /// A space and one that does not break are one glyph: what is copied from the page
    /// is the plain one, whichever was written first. And the glyph is in one font,
    /// though its face was given twice.
    #[test]
    fn a_glyph_says_the_plainest_of_its_letters() {
        let face = || Rc::new(boxes::font(&boxes::tables()).unwrap());
        for order in [[" ", "\u{a0}"], ["\u{a0}", " "]] {
            let mut b = PdfBuilder::new();
            let objects = order.map(|s| b.letter(&face(), 3, s).0);
            assert_eq!(objects[0], objects[1]);
            assert_eq!(b.letters.held.iter().map(|h| h.letters.clone()).collect::<Vec<_>>(), [BTreeMap::from([(3, " ".to_string())])]);
        }
    }

    /// A letter that is drawn as its neighbours have it is not printed by a list of
    /// letters, though the face has it; and a face that stands in prints what it is for.
    #[test]
    fn a_face_prints_the_letters_it_is_for() {
        let mut of = boxes::tables();
        let cmap = of.get_mut(b"cmap").unwrap();
        // An alef where the sun is.
        for at in [12 + 14 + 4, 12 + 16 + 8 + 4] { cmap[at..at + 2].copy_from_slice(&0x627u16.to_be_bytes()); }
        cmap[12 + 16 + 16 + 4..][..2].copy_from_slice(&4u16.wrapping_sub(0x627).to_be_bytes());
        let file = Rc::new(boxes::font(&of).unwrap());
        assert_eq!(file.glyph('\u{627}'), Some(4));
        let face = |only: Option<&str>| PrintedFace { file: file.clone(), thicker: 0.0, slant: 0.0, only: only.map(|o| o.chars().collect()) };
        assert_eq!(['A', 'B', '\u{627}'].map(|c| face(None).glyph(c)), [Some(1), Some(2), None]);
        assert_eq!(['A', 'B'].map(|c| face(Some("B")).glyph(c)), [None, Some(2)]);
        for (c, needs) in [('\u{58f}', false), ('א', true), ('ع', true), ('ह', true), ('ไ', false), ('བ', true), ('ა', false), ('ក', true), ('ﷲ', true), ('ﺀ', true), ('\u{feff}', false), ('𐤀', true)] {
            assert_eq!(needs_its_neighbours(c), needs, "{c:?}");
        }
    }

    /// The hundreds a list of letters is written in, and a letter past the first 65,536.
    #[test]
    fn what_the_numbers_say_is_written_a_hundred_at_a_time() {
        let codes: Vec<(u16, u16, String)> = (0..150)
            .map(|n| (n, n, "a".to_string()))
            .chain([(150, 150, "\u{1f600}".to_string()), (151, 151, "ffi".to_string())])
            .collect();
        let said = as_text(&codes);
        assert!(said.contains("100 beginbfchar\n<0000> <0061>\n") && said.contains("52 beginbfchar\n<0064> <0061>\n"), "{said}");
        assert!(said.contains("<0096> <D83DDE00>\n<0097> <006600660069>\nendbfchar"), "{said}");
    }

    #[test]
    fn visual_ltr_reverses_rtl_spans_and_keeps_ltr() {
        let s = |t| visual_ltr(t).into_iter().collect::<String>();
        assert_eq!(s("Emoji 😀 end"), "Emoji 😀 end");
        assert_eq!(s("हिन्दी"), "हिन्दी");
        // Single RTL word reversed for PDF visual LTR order.
        assert_eq!(s("עברית"), "תירבע");
        // Multi-word RTL span reversed whole (spaces between RTL words included),
        // leaving trailing LTR Devanagari untouched.
        assert_eq!(s("עברית  العربية  हिन्दी"), "ةيبرعلا  תירבע  हिन्दी");
        assert_eq!(s("Hello עברית world"), "Hello תירבע world");
    }

    #[test]
    fn empty_ttf_has_valid_header_and_checksum() {
        let bytes = empty_ttf(12);
        assert_eq!(&bytes[0..4], &[0, 1, 0, 0]);
        assert_eq!(u16::from_be_bytes([bytes[4], bytes[5]]), 9);
        assert_eq!(bytes.len() % 4, 0);
        let sum = bytes.chunks_exact(4).fold(0u32, |acc, c| acc.wrapping_add(u32::from_be_bytes([c[0], c[1], c[2], c[3]])));
        assert_eq!(sum, 0xB1B0_AFBA, "whole-font checksum adjustment must equal 0xB1B0AFBA");
    }
}
