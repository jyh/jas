//! What stands about an artboard, over the drawing (CANVAS.md, "What is painted,
//! from the bottom up", layers 4 to 8), through any [`Painter`]: a native frame's.
//! The web draws the same in `canvas::render`; the two are kept beside each other
//! as the marks of the selection are ([`crate::painter::selection_overlay`]).

use crate::document::artboard::Artboard;
use crate::document::document::Document;
use crate::document::document_setup::DocumentSetup;
use crate::geometry::element::{Color, LineCap, LineJoin, PathCommand};
use crate::painter::{Brush, Painter, Rect, StrokeStyle, TextRun};

const BORDER: (u8, u8, u8) = (48, 48, 48);
const BLEED: (u8, u8, u8) = (229, 0, 0);
const SELECTED: (u8, u8, u8) = (0, 120, 215);
const MARK: (u8, u8, u8) = (150, 150, 150);
const LABEL: (u8, u8, u8) = (200, 200, 200);

const LABEL_SIZE: f64 = 11.0;
/// How far the letters of [`LABEL_SIZE`] reach below their baseline: what stands 3 pt
/// over the artboard is the label's lower edge, and a run of text is placed by its baseline.
const LABEL_BELOW: f64 = 0.25 * LABEL_SIZE;

fn ink((r, g, b): (u8, u8, u8)) -> Brush {
    Brush::Solid(Color::rgb(f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0))
}

fn pen(width: f64, dash: &[f64]) -> StrokeStyle {
    StrokeStyle { width, cap: LineCap::Butt, join: LineJoin::Miter, miter: 10.0, dash: dash.to_vec(), dash_offset: 0.0 }
}

/// The artboard with its bleed; none when no side has any.
pub fn bleed_rect(ab: &Artboard, s: &DocumentSetup) -> Option<Rect> {
    ([s.bleed_top, s.bleed_right, s.bleed_bottom, s.bleed_left] != [0.0; 4]).then(|| Rect {
        x: ab.x - s.bleed_left,
        y: ab.y - s.bleed_top,
        w: ab.width + s.bleed_left + s.bleed_right,
        h: ab.height + s.bleed_top + s.bleed_bottom,
    })
}

/// `selected`: the ids of the artboards selected in the Artboards panel.
pub fn draw_artboard_marks(p: &mut dyn Painter, doc: &Document, selected: &[String]) {
    for ab in &doc.artboards {
        p.stroke_rect(Rect { x: ab.x, y: ab.y, w: ab.width, h: ab.height }, &ink(BORDER), &pen(1.0, &[]), 1.0);
    }
    for r in doc.artboards.iter().filter_map(|ab| bleed_rect(ab, &doc.document_setup)) {
        p.stroke_rect(r, &ink(BLEED), &pen(1.0, &[4.0, 4.0]), 1.0);
    }
    for ab in doc.artboards.iter().filter(|ab| selected.contains(&ab.id)) {
        let r = Rect { x: ab.x - 1.5, y: ab.y - 1.5, w: ab.width + 3.0, h: ab.height + 3.0 };
        p.stroke_rect(r, &ink(SELECTED), &pen(2.0, &[]), 0.95);
    }
    for (i, ab) in doc.artboards.iter().enumerate() {
        let label = TextRun::FastRun {
            font: "normal normal sans-serif".into(), size: LABEL_SIZE, text: format!("{}  {}", i + 1, ab.name),
            letter_spacing: 0.0, x: ab.x, y: ab.y - 3.0 - LABEL_BELOW,
        };
        p.draw_text_run(&label, &ink(LABEL), 1.0);
    }
    for ab in &doc.artboards {
        draw_own_marks(p, ab);
    }
}

fn draw_own_marks(p: &mut dyn Painter, ab: &Artboard) {
    let (cx, cy) = (ab.x + ab.width / 2.0, ab.y + ab.height / 2.0);
    let mut cross = |across: f64, down: f64| {
        let path = [
            PathCommand::MoveTo { x: cx - across, y: cy }, PathCommand::LineTo { x: cx + across, y: cy },
            PathCommand::MoveTo { x: cx, y: cy - down }, PathCommand::LineTo { x: cx, y: cy + down },
        ];
        p.stroke_path(&path, &ink(MARK), &pen(1.0, &[]), 1.0);
    };
    if ab.show_center_mark { cross(5.0, 5.0); }
    if ab.show_cross_hairs { cross(ab.width / 2.0, ab.height / 2.0); }
    if ab.show_video_safe_areas {
        for part in [0.9, 0.8] {
            let (w, h) = (ab.width * part, ab.height * part);
            p.stroke_rect(Rect { x: cx - w / 2.0, y: cy - h / 2.0, w, h }, &ink(MARK), &pen(1.0, &[]), 1.0);
        }
    }
}
