//! A sheet of the print job through the [`Painter`] seam (ARTBOARDS_PRINT.md, The
//! picture of the page): what `canvas::page_picture` draws on the web's canvas.

use crate::document::artboard::ArtboardFill;
use crate::document::document::Document;
use crate::geometry::element::{Color, LineCap, LineJoin, PathCommand};
use crate::geometry::print_pages::{active_bleed, artwork_scale, marks, Mark, Page, Sheet};
use crate::painter::{Brush, EllipseArc, FillRule, Painter, Rect, StrokeStyle, TextRun, Transform};

/// The sheet on a picture `w` by `h`, over the whole of it. `printed`: the document
/// [`as_printed`](crate::geometry::print_pages::as_printed), which the page is of.
pub fn emit_sheet(p: &mut dyn Painter, printed: &Document, page: &Page, sheet: &Sheet, w: f64, h: f64) {
    let (kx, ky) = (w / sheet.w, h / sheet.h);
    p.fill_rect(Rect { x: 0.0, y: 0.0, w, h }, &Brush::Solid(Color::rgb(1.0, 1.0, 1.0)), 1.0);
    p.push_state(Transform { a: kx * sheet.scale, b: 0.0, c: 0.0, d: ky * sheet.scale, e: kx * sheet.x, f: ky * sheet.y });
    // The artboard's corner on the page, y down, and the paper under it as far as the bleed.
    let (left, top) = (page.trim_x_off, page.h - page.trim_y_off - page.src_h);
    let (bt, br, bb, bl) = active_bleed(printed);
    let paper = Rect { x: left - bl, y: top - bt, w: page.src_w + bl + br, h: page.src_h + bt + bb };
    p.push_state(Transform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 });
    p.clip(&[
        PathCommand::MoveTo { x: paper.x, y: paper.y },
        PathCommand::LineTo { x: paper.x + paper.w, y: paper.y },
        PathCommand::LineTo { x: paper.x + paper.w, y: paper.y + paper.h },
        PathCommand::LineTo { x: paper.x, y: paper.y + paper.h },
        PathCommand::ClosePath,
    ], FillRule::NonZero);
    match &page.board {
        Some(fill) => fill_board(p, fill, paper),
        None => for ab in &printed.artboards {
            fill_board(p, &ab.fill, Rect { x: left + ab.x - page.src_x, y: top + ab.y - page.src_y, w: ab.width, h: ab.height });
        },
    }
    let s = artwork_scale(printed);
    let (x, y) = (left + printed.print_preferences.placement_x, top + printed.print_preferences.placement_y);
    p.push_state(Transform { a: s, b: 0.0, c: 0.0, d: s, e: x - s * page.src_x, f: y - s * page.src_y });
    crate::document::paint::emit_document(p, printed);
    p.pop_state();
    p.pop_state();
    for mark in marks(printed, page) {
        emit_mark(p, page.h, &mark);
    }
    p.pop_state();
}

fn fill_board(p: &mut dyn Painter, fill: &ArtboardFill, at: Rect) {
    if let ArtboardFill::Color(hex) = fill
        && let Some(c) = Color::from_hex(hex)
    {
        p.fill_rect(at, &Brush::Solid(c), 1.0);
    }
}

/// `up` turns the marks' y, which runs up from the page's foot.
fn emit_mark(p: &mut dyn Painter, up: f64, mark: &Mark) {
    let black = Brush::Solid(Color::BLACK);
    match mark {
        Mark::Lines { width, lines, circle } => {
            let pen = StrokeStyle { width: *width, cap: LineCap::Butt, join: LineJoin::Miter, miter: 10.0, dash: vec![], dash_offset: 0.0 };
            let path: Vec<PathCommand> = lines.iter().flat_map(|[x1, y1, x2, y2]| {
                [PathCommand::MoveTo { x: *x1, y: up - y1 }, PathCommand::LineTo { x: *x2, y: up - y2 }]
            }).collect();
            p.stroke_path(&path, &black, &pen, 1.0);
            if let Some((x, y, r)) = circle {
                p.stroke_ellipse_arc(&EllipseArc::circle(*x, up - y, *r), &black, &pen, crate::geometry::element::StrokeAlign::Center, 1.0);
            }
        }
        Mark::Square { x, y, side, rgb: [r, g, b] } => {
            p.fill_rect(Rect { x: *x, y: up - y - side, w: *side, h: *side }, &Brush::Solid(Color::rgb(*r, *g, *b)), 1.0);
        }
        Mark::Text { x, y, text } => {
            p.draw_text_run(&TextRun::FastRun { font: "normal normal Helvetica, Arial, sans-serif".into(), size: 6.0, text: text.clone(),
                letter_spacing: 0.0, x: *x, y: up - y }, &black, 1.0);
        }
    }
}
