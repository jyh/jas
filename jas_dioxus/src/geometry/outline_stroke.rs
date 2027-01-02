//! Outline Stroke: what an element becomes whose stroke is made a shape of its
//! own (specification/STROKES.md, *Outline Stroke*). The shape looks as the
//! painter draws the stroke (`painter::element_render`, `emit_shape`); how the
//! area is found is in `algorithms::stroke_area`.
//!
//! Mirrors `JasSwift/Sources/Geometry/OutlineStroke.swift`.

use std::rc::Rc;

use super::boolean_result::{of_outline, path};
use super::element::*;
use super::live::{ElementRef, ElementResolver, LiveElement, LiveVariant, VisitSet};
use crate::algorithms::arrow_trim::{past_ends, trim_path};
use crate::algorithms::boolean::{PolyFillRule, RESULT_FILL_RULE};
use crate::algorithms::dash_renderer::expand_dashed_stroke;
use crate::algorithms::gradient_remap::kept_in_place;
use crate::algorithms::outline::{ring_area, Outline};
use crate::algorithms::stroke_area::{area, dashes, lines_of, strokes, Covering, Pen};
use crate::algorithms::{arrowheads, brush_json::*, offset_path};
use crate::painter::element_render::{ellipse_path, gradient_bbox, poly_path, rect_geometry_path};

/// What `elem` becomes. None when there is nothing in it to outline: no stroke
/// is drawn, it is a text or locked, or it reaches too far.
pub fn outlined(elem: &Element, resolver: &dyn ElementResolver) -> Option<Element> {
    made(elem, resolver, &mut Vec::new())
}

fn made(elem: &Element, resolver: &dyn ElementResolver, open: &mut Vec<ElementRef>) -> Option<Element> {
    if elem.common().locked {
        return None;
    }
    let mut all = |children: &[Rc<Element>]| -> Option<Vec<Rc<Element>>> {
        let new: Vec<Option<Element>> = children.iter().map(|c| made(c, resolver, open)).collect();
        new.iter().any(Option::is_some).then(||
            new.into_iter().zip(children).map(|(new, old)| new.map_or_else(|| old.clone(), Rc::new)).collect())
    };
    match elem {
        Element::Text(_) | Element::TextPath(_) => None,
        Element::Group(g) => Some(Element::Group(GroupElem { children: all(&g.children)?, ..g.clone() })),
        Element::Layer(l) => Some(Element::Layer(LayerElem { children: all(&l.children)?, ..l.clone() })),
        Element::Live(LiveVariant::Reference(r)) => {
            if open.contains(&r.target) {
                return None;
            }
            let mut plain = r.detached(resolver)?;
            clear_ids(&mut plain);
            open.push(r.target.clone());
            let new = made(&plain, resolver, open);
            open.pop();
            let mut new = new?;
            new.common_mut().id = r.common.id.clone();
            Some(new)
        }
        Element::Live(LiveVariant::Transformed(t)) => match t.released() {
            // What keeps its operation is taken as the shape it shows.
            Element::Live(LiveVariant::Transformed(t)) => {
                let shown = super::transformed::drawn_kept_with(&t, resolver, |shown, within| made(shown, within, open))??;
                Some(super::transformed::wearing(&t.common, shown))
            }
            plain => made(&plain, resolver, open),
        },
        _ => shape(elem, resolver),
    }
}

/// Whether [`outlined`] would find a stroke to outline, without reckoning it.
pub fn has_stroke(elem: &Element, resolver: &dyn ElementResolver) -> bool {
    fn seen(elem: &Element, resolver: &dyn ElementResolver, open: &mut Vec<ElementRef>) -> bool {
        if elem.common().locked {
            return false;
        }
        match elem {
            Element::Text(_) | Element::TextPath(_) => false,
            Element::Group(_) | Element::Layer(_) => elem.children().into_iter().flatten().any(|c| seen(c, resolver, open)),
            Element::Live(LiveVariant::Reference(r)) => {
                if open.contains(&r.target) {
                    return false;
                }
                let Some(original) = r.drawn(resolver) else { return false };
                open.push(r.target.clone());
                // The copy has a lock of its own; its original's does not count.
                let mut original = (*original).clone();
                original.common_mut().locked = false;
                let found = seen(&original, resolver, open);
                open.pop();
                found
            }
            Element::Live(LiveVariant::Transformed(t)) => seen(&t.child, resolver, open),
            _ => is_stroked(elem),
        }
    }
    seen(elem, resolver, &mut Vec::new())
}

fn width_points(elem: &Element) -> &[StrokeWidthPoint] {
    match elem {
        Element::Line(e) => &e.width_points,
        Element::Path(e) => &e.width_points,
        _ => &[],
    }
}

fn is_stroked(elem: &Element) -> bool {
    elem.stroke().is_some_and(|s| s.width > 0.0 || !width_points(elem).is_empty())
        || matches!(elem, Element::Path(e) if e.stroke.is_some() && e.stroke_brush.as_deref().is_some_and(|b| lookup_brush(b).is_some()))
}

/// The path that is stroked, and the rule that says what is inside it.
fn stroked_path(elem: &Element, resolver: &dyn ElementResolver) -> Option<(Vec<PathCommand>, FillRule)> {
    let plain = |d| Some((d, FillRule::NonZero));
    match elem {
        Element::Line(e) => plain(vec![PathCommand::MoveTo { x: e.x1, y: e.y1 }, PathCommand::LineTo { x: e.x2, y: e.y2 }]),
        Element::Rect(e) => plain(rect_geometry_path(e)),
        Element::Ellipse(e) => plain(ellipse_path(e)),
        Element::Polyline(e) if !e.points.is_empty() => plain(poly_path(&e.points, false)),
        Element::Polygon(e) if !e.points.is_empty() => plain(poly_path(&e.points, true)),
        Element::Path(e) => Some((e.d.clone(), e.fill_rule)),
        Element::Live(v) => {
            let mut visiting = VisitSet::new();
            let outline = match v {
                LiveVariant::CompoundShape(c) => c.evaluate_with(resolver, &mut visiting),
                LiveVariant::Recorded(r) => r.evaluate_with(resolver, &mut visiting),
                LiveVariant::Generated(g) => g.evaluate_with(resolver, &mut visiting),
                _ => return None,
            };
            Some((outline.to_path(), RESULT_FILL_RULE.into()))
        }
        _ => None,
    }
}

/// A shape and what it is painted with.
struct Inked {
    shape: Element,
    fill: Fill,
    /// Whether the stroke's gradient lies over the colour.
    graded: bool,
}

/// What a shape that is no container becomes.
fn shape(elem: &Element, resolver: &dyn ElementResolver) -> Option<Element> {
    let s = elem.stroke().filter(|_| is_stroked(elem))?;
    let (d, rule) = stroked_path(elem, resolver)?;
    let parts = match elem {
        Element::Path(e) => e.stroke_brush.as_deref().and_then(lookup_brush)
            .and_then(|master| brushed(e, s, &effective_brush(&master, e.stroke_brush_overrides.as_deref()))),
        _ => None,
    };
    let parts = match parts {
        Some(parts) => parts,
        None => drawn(elem, s, &d, rule),
    };
    if parts.is_empty() {
        return None;
    }
    let old = gradient_bbox(elem);
    let gradient = elem.stroke_gradient().filter(|g| is_drawn(g));
    let mut children: Vec<Element> = parts.into_iter().map(|part| {
        let over = gradient.filter(|_| part.graded).map(|g| Box::new(kept_in_place(g, old, gradient_bbox(&part.shape), None)));
        with_fill_gradient(&with_fill(&part.shape, Some(part.fill)), over)
    }).collect();
    if elem.fill().is_some() || elem.fill_gradient().is_some() {
        children.insert(0, without_stroke(elem, old));
    }
    let common = CommonProps { tool_origin: None, ..elem.common().clone() };
    if children.len() == 1 {
        let mut one = children.remove(0);
        *one.common_mut() = common;
        return Some(one);
    }
    Some(Element::Group(GroupElem {
        children: children.into_iter().map(Rc::new).collect(), common, isolated_blending: false, knockout_group: false,
    }))
}

/// Whether a gradient is drawn, and not the colour under it.
fn is_drawn(g: &Gradient) -> bool {
    g.stops.len() > 1 && g.gtype != GradientType::Freeform
}

/// `elem` with its fill alone, for a place in a group that wears the rest. A
/// path lays its gradient over its stroke too, so the gradient is told anew.
fn without_stroke(elem: &Element, old: Bounds) -> Element {
    let mut plain = with_stroke_gradient(&with_stroke(elem, None), None);
    if let Element::Path(p) = &mut plain {
        (p.width_points, p.stroke_brush, p.stroke_brush_overrides) = (Vec::new(), None, None);
    }
    *plain.common_mut() = CommonProps::default();
    let new = gradient_bbox(&plain);
    match elem.fill_gradient() {
        Some(g) if is_drawn(g) => with_fill_gradient(&plain, Some(Box::new(kept_in_place(g, old, new, None)))),
        _ => plain,
    }
}

fn polygon(points: &[(f64, f64)]) -> Outline {
    Outline::from_points(points, PolyFillRule::NonZero)
}

/// The same area wound one way, so that no two of them undo each other.
fn wound(o: Outline) -> Outline {
    let turned = |r: Vec<_>| if ring_area(&r) < 0.0 { r.iter().rev().map(|s: &crate::algorithms::outline::Side| s.reversed()).collect() } else { r };
    Outline { rings: o.rings.into_iter().map(turned).collect(), rule: o.rule }
}

/// A stroke without a brush: the line, and the arrowheads that are not one
/// with it.
fn drawn(elem: &Element, s: &Stroke, d: &[PathCommand], rule: FillRule) -> Vec<Inked> {
    let widths = width_points(elem);
    let arrows = matches!(elem, Element::Line(_) | Element::Polyline(_) | Element::Path(_));
    let (start, end) = if arrows { arrowheads::setbacks(s) } else { (0.0, 0.0) };
    let cut = (start > 0.0 || end > 0.0).then(|| trim_path(d, start, end));
    let line = cut.as_deref().unwrap_or(d);
    let align = s.on(is_closed_path(d));
    let width = if align == StrokeAlign::Center { s.width } else { s.width * 2.0 };
    let pen = Pen { width, join: s.linejoin, miter: s.miter_limit };
    let mut c = Covering::default();
    let widest = if widths.is_empty() { width } else {
        use offset_path::{flatten_outline, variable_width_outline_line, variable_width_outlines, CAP_ARC_STEPS};
        let outlines = match *line {
            [PathCommand::MoveTo { x: x1, y: y1 }, PathCommand::LineTo { x: x2, y: y2 }] => vec![variable_width_outline_line(x1, y1, x2, y2, widths, s.linecap)],
            _ => variable_width_outlines(line, widths, s.linecap),
        };
        c.line = outlines.iter().map(|o| polygon(&flatten_outline(o, CAP_ARC_STEPS))).collect();
        widths.iter().fold(0.0, |w: f64, p| w.max(2.0 * p.width_left).max(2.0 * p.width_right))
    };
    if widths.is_empty() {
        let dashed = !s.dash_array().is_empty();
        c.line = if dashed && s.dash_align_anchors {
            strokes(&lines_of(&expand_dashed_stroke(line, s.dash_array(), true).concat(), s.linecap), &pen)
        } else {
            let mut lines = lines_of(line, s.linecap);
            if matches!(elem, Element::Ellipse(_)) {
                // It is drawn as a line that comes back, and is not joined there.
                lines.iter_mut().for_each(|l| l.closed = false);
            }
            if dashed {
                lines = lines.iter().flat_map(|l| dashes(l, s.dash_array(), s.dash_offset)).collect();
            }
            strokes(&lines, &pen)
        };
        match align {
            StrokeAlign::Center => {}
            StrokeAlign::Inside => c.within = Some(Outline::from_path(d, rule.into())),
            StrokeAlign::Outside => c.without.push(Outline::from_path(d, PolyFillRule::EvenOdd)),
        }
    }
    // The end that was cut for a head is square, whatever the cap.
    if let Some([before, after]) = cut.as_deref().filter(|_| s.linecap != LineCap::Butt).and_then(|cut| past_ends(cut, widest)) {
        for (back, past) in [(start, before), (end, after)] {
            if back > 0.0 {
                c.without.push(Outline::from_path(&past, PolyFillRule::NonZero));
            }
        }
    }
    let ink = Fill { color: s.color, opacity: s.opacity };
    let heads = if arrows { arrowheads::heads(d, s) } else { vec![] };
    c.beside = heads.iter().filter(|h| h.filled).map(|h| wound(Outline::from_path(&h.path, PolyFillRule::NonZero))).collect();
    let mut parts: Vec<Inked> = area(&c, if widths.is_empty() { width } else { widest }).iter()
        .filter_map(|o| Some(Inked { shape: of_outline(o, false)?, fill: ink, graded: true })).collect();
    // A hollow head is white, with a line of 1 pt round it.
    let thin = Pen { width: 1.0, join: LineJoin::Miter, miter: 10.0 };
    for head in heads.iter().filter(|h| !h.filled) {
        parts.push(Inked { shape: path(head.path.clone(), FillRule::NonZero), fill: Fill { color: Color::WHITE, opacity: s.opacity }, graded: false });
        let round = Covering { line: strokes(&lines_of(&head.path, LineCap::Butt), &thin), ..Covering::default() };
        parts.extend(area(&round, 1.0).and_then(|o| of_outline(&o, false)).map(|shape| Inked { shape, fill: ink, graded: true }));
    }
    parts
}

/// The stroke as a brush draws it. None for a brush that draws none.
fn brushed(e: &PathElem, s: &Stroke, brush: &serde_json::Value) -> Option<Vec<Inked>> {
    use crate::algorithms::{art_along_path::art_along_path, bristle_stroke::bristle_stroke,
                            calligraphic_outline::calligraphic_outline, pattern_along_path::pattern_along_path};
    let pieces = path_pieces(&e.d);
    let ink = Fill { color: s.color, opacity: s.opacity };
    let polygons: Vec<Vec<(f64, f64)>> = if let Some(b) = calligraphic_from_json(brush) {
        pieces.iter().map(|piece| calligraphic_outline(piece, &b)).collect()
    } else if let Some(b) = art_from_json(brush, s.width) {
        pieces.iter().flat_map(|piece| art_along_path(piece, &b)).collect()
    } else if let Some(b) = pattern_from_json(brush, s.width) {
        pieces.iter().flat_map(|piece| pattern_along_path(piece, &b)).collect()
    } else if let Some(b) = bristle_from_json(brush, s.width) {
        // Bristles build up where they cross, so each is a shape of its own, at
        // the brush's opacity; the stroke's does not count.
        let pen = Pen { width: b.line_width(), join: LineJoin::Miter, miter: 10.0 };
        return Some(pieces.iter().flat_map(|piece| bristle_stroke(piece, &b)).filter(|l| l.len() > 1).filter_map(|l| {
            let c = Covering { line: strokes(&lines_of(&poly_path(&l, false), LineCap::Round), &pen), ..Covering::default() };
            let shape = of_outline(&area(&c, pen.width)?, false)?;
            Some(Inked { shape, fill: Fill { color: s.color, opacity: b.alpha() }, graded: true })
        }).collect());
    } else {
        return None;
    };
    let c = Covering { line: polygons.iter().filter(|p| p.len() > 2).map(|p| wound(polygon(p))).collect(), ..Covering::default() };
    // The polygons are as fine as they are, however thin the line.
    Some(area(&c, s.width.max(1.0)).iter().filter_map(|o| Some(Inked { shape: of_outline(o, false)?, fill: ink, graded: true })).collect())
}

#[cfg(test)]
mod tmp_dump {
    use super::*;
    #[test]
    fn dump_pairs() {
        let Ok(dir) = std::env::var("OS_OUT") else { return };
        let data: serde_json::Value = serde_json::from_str(include_str!("../../../test_fixtures/paint/strokes.json")).unwrap();
        let _libs = register_brush_libraries(data["brushes"].clone());
        let mut out = vec![];
        let more: serde_json::Value = serde_json::from_str(include_str!("../../../test_fixtures/paint/outline_stroke.json")).unwrap();
        for c in data["cases"].as_array().unwrap().iter().chain(more["cases"].as_array().unwrap()) {
            let name = c["name"].as_str().unwrap();
            let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" xmlns:jas="urn:jas:1" viewBox="0 0 320 320" width="320" height="320"><defs>{}</defs><g inkscape:groupmode="layer">{}</g></svg>"#, c["defs"].as_str().unwrap_or(""), c["drawn"].as_str().unwrap());
            let doc = crate::geometry::svg::svg_to_document(&svg);
            let resolver = crate::document::id_index::DocResolver::new(&doc);
            let t = std::time::Instant::now();
            let new = outlined(&doc.layers[0], &resolver);
            let ms = t.elapsed().as_secs_f64() * 1e3;
            let mut after = doc.clone();
            if let Some(n) = &new { after.layers[0] = n.clone(); }
            out.push(serde_json::json!({"name": name, "done": new.is_some(), "ms": ms, "svg": svg,
                "after": crate::geometry::svg::document_to_svg(&after)}));
        }
        std::fs::write(format!("{dir}/pairs.json"), serde_json::to_string(&out).unwrap()).unwrap();
    }
}
