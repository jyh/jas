//! The Print dialog's picture of a sheet (specification/ARTBOARDS_PRINT.md, The
//! picture of the page): what the PDF has there, drawn by the walk that draws the
//! canvas, on a canvas of its own.

use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement};

use super::ctx_guard::CtxSaveGuard;
use crate::document::document::Document;
use crate::geometry::print_pages::{active_bleed, artwork_scale, as_printed, marks, Mark, Page, Sheet};

/// A sheet of the job on a canvas `w` by `h` pixels, as the address of a PNG.
pub fn data_url(doc: &Document, page: &Page, sheet: &Sheet, w: u32, h: u32, brushes: &serde_json::Value) -> Option<String> {
    let canvas: HtmlCanvasElement = web_sys::window()?.document()?.create_element("canvas").ok()?.dyn_into().ok()?;
    canvas.set_width(w);
    canvas.set_height(h);
    let ctx: CanvasRenderingContext2d = canvas.get_context("2d").ok()??.dyn_into().ok()?;
    draw(&ctx, w, h, doc, page, sheet, brushes);
    canvas.to_data_url().ok()
}

fn draw(ctx: &CanvasRenderingContext2d, w: u32, h: u32, doc: &Document, page: &Page, sheet: &Sheet, brushes: &serde_json::Value) {
    ctx.set_fill_style_str("#ffffff");
    ctx.fill_rect(0.0, 0.0, w as f64, h as f64);
    ctx.scale(w as f64 / sheet.w, h as f64 / sheet.h).ok();
    ctx.translate(sheet.x, sheet.y).ok();
    ctx.scale(sheet.scale, sheet.scale).ok();
    // The artboard's corner on the page, y down, and the paper under it as far as the bleed.
    let (left, top) = (page.trim_x_off, page.h - page.trim_y_off - page.src_h);
    let (bt, br, bb, bl) = active_bleed(doc);
    {
        let _inside = CtxSaveGuard::new(ctx);
        ctx.begin_path();
        ctx.rect(left - bl, top - bt, page.src_w + bl + br, page.src_h + bt + bb);
        ctx.clip();
        match &page.board {
            Some(fill) => fill_board(ctx, fill, left - bl, top - bt, page.src_w + bl + br, page.src_h + bt + bb),
            None => for ab in &doc.artboards {
                fill_board(ctx, &ab.fill, left + ab.x - page.src_x, top + ab.y - page.src_y, ab.width, ab.height);
            },
        }
        let s = artwork_scale(doc);
        ctx.translate(left + doc.print_preferences.placement_x, top + doc.print_preferences.placement_y).ok();
        ctx.scale(s, s).ok();
        ctx.translate(-page.src_x, -page.src_y).ok();
        super::render::render_layers(ctx, w, h, &as_printed(doc), brushes);
    }
    for mark in marks(doc, page) {
        draw_mark(ctx, page.h, &mark);
    }
}

fn fill_board(ctx: &CanvasRenderingContext2d, fill: &crate::document::artboard::ArtboardFill, x: f64, y: f64, w: f64, h: f64) {
    if let crate::document::artboard::ArtboardFill::Color(hex) = fill {
        ctx.set_fill_style_str(hex);
        ctx.fill_rect(x, y, w, h);
    }
}

/// `up` turns the marks' y, which runs up from the page's foot.
fn draw_mark(ctx: &CanvasRenderingContext2d, up: f64, mark: &Mark) {
    match mark {
        Mark::Lines { width, lines, circle } => {
            ctx.set_stroke_style_str("#000000");
            ctx.set_line_width(*width);
            ctx.begin_path();
            for [x1, y1, x2, y2] in lines {
                ctx.move_to(*x1, up - y1);
                ctx.line_to(*x2, up - y2);
            }
            if let Some((x, y, r)) = circle {
                ctx.move_to(x + r, up - y);
                ctx.ellipse(*x, up - y, *r, *r, 0.0, 0.0, std::f64::consts::TAU).ok();
            }
            ctx.stroke();
        }
        Mark::Square { x, y, side, rgb } => {
            let [r, g, b] = rgb.map(|n| (n * 255.0) as u8);
            ctx.set_fill_style_str(&format!("rgb({r},{g},{b})"));
            ctx.fill_rect(*x, up - y - side, *side, *side);
        }
        Mark::Text { x, y, text } => {
            ctx.set_fill_style_str("#000000");
            ctx.set_font("6px Helvetica, Arial, sans-serif");
            ctx.fill_text(text, *x, up - y).ok();
        }
    }
}
