//! Of which type an element is that a boolean operation makes, or Expand
//! (specification/BOOLEAN.md, *The type of a result*). What it wears is the
//! caller's.

use std::rc::Rc;

use super::element::{CommonProps, Element, FillRule, PathCommand, PathElem, PolygonElem, Transform};
use super::live::Leaf;
use crate::algorithms::boolean::{PolyFillRule, RESULT_FILL_RULE};
use crate::algorithms::outline::{Outline, Pt};
use crate::algorithms::outline_boolean::Region;
use crate::algorithms::outline_tidy::without_idle;

/// The outline of a result as an element without paint: one ring of straight
/// sides a `polygon`, all else one `path`, read even-odd. `as_path` is for one
/// that keeps width points or a brush. None when there is nothing.
pub fn of_outline(outline: &Outline, as_path: bool) -> Option<Element> {
    if outline.is_empty() {
        return None;
    }
    let common = CommonProps::default();
    if outline.rings.len() == 1 && outline.is_straight() && !as_path {
        let points = outline.rings[0].iter().map(|s| s.a).collect();
        return Some(Element::Polygon(PolygonElem {
            points, fill: None, stroke: None, common, fill_gradient: None, stroke_gradient: None,
        }));
    }
    Some(path(outline.to_path(), RESULT_FILL_RULE.into()))
}

/// A path without paint.
pub fn path(d: Vec<PathCommand>, fill_rule: FillRule) -> Element {
    Element::Path(PathElem {
        d, fill: None, stroke: None, width_points: Vec::new(), common: CommonProps::default(), fill_gradient: None,
        stroke_gradient: None, fill_rule, stroke_brush: None, stroke_brush_overrides: None,
    })
}

/// A result of several operands, in the coordinates that `wears` leads out of:
/// the transform that the result will wear. One whose outline is just that of a
/// leaf has the leaf's type and numbers.
pub(crate) fn of_several(region: &Region, operands: &[Vec<Leaf>], wears: Option<Transform>, remove_idle: bool) -> Option<Element> {
    if region.is_empty() {
        return None;
    }
    let leaf = operands.iter().enumerate().find_map(|(i, o)| {
        o.iter().enumerate().find(|(k, l)| l.frame == wears && region.is_leaf(i, *k, &l.outline)).and_then(|(_, l)| bare(&l.elem))
    });
    let tidied = |o: Outline| if remove_idle { tidy(&o) } else { o };
    // A leaf's own numbers without its idle anchors, which are told in the
    // parent's lengths.
    let own = |o: Outline| {
        let there = tidy(&wears.map_or_else(|| o.clone(), |t| o.mapped(&t)));
        if there.sides().count() == o.sides().count() { o } else { back(&there, wears) }
    };
    let corners = |points: &[Pt]| own(Outline::from_points(points, PolyFillRule::NonZero)).anchors().remove(0);
    match leaf {
        Some(Element::Polygon(mut p)) if remove_idle => {
            p.points = corners(&p.points);
            Some(Element::Polygon(p))
        }
        // Closed by its first point once more.
        Some(Element::Polyline(mut p)) if remove_idle => {
            p.points = corners(&p.points);
            p.points.push(p.points[0]);
            Some(Element::Polyline(p))
        }
        Some(Element::Path(mut p)) if remove_idle => {
            p.d = own(Outline::from_path(&p.d, p.fill_rule.into())).to_path();
            Some(Element::Path(p))
        }
        Some(e) => Some(e),
        None => {
            let outline = back(&region.outline(), wears);
            let made = of_outline(&outline, false)?;
            Some(match made {
                Element::Polygon(mut p) => {
                    p.points = back(&tidied(region.outline()), wears).anchors().remove(0);
                    Element::Polygon(p)
                }
                _ => path(back(&tidied(region.outline()), wears).to_path(), RESULT_FILL_RULE.into()),
            })
        }
    }
}

/// A leaf as it is, without what it wears: its type and its numbers where
/// nothing lies between them and the result, else its own outline.
pub(crate) fn of_leaf(leaf: &Leaf) -> Option<Element> {
    let own = if leaf.frame.is_none() { bare(&leaf.elem) } else { None };
    own.or_else(|| {
        let rule = leaf.outline.rule;
        // A polygon is read by the nonzero rule.
        if rule == PolyFillRule::NonZero {
            if let Some(e @ Element::Polygon(_)) = of_outline(&leaf.outline, false) {
                return Some(e);
            }
        }
        Some(path(leaf.outline.to_path(), rule.into()))
    })
}

/// Without idle anchors.
pub fn tidy(outline: &Outline) -> Outline {
    Outline { rings: outline.rings.iter().map(|r| without_idle(r)).collect(), rule: outline.rule }
}

/// From the parent's coordinates into those of an element that wears `t`,
/// which has an inverse.
pub fn back(outline: &Outline, t: Option<Transform>) -> Outline {
    match t.and_then(|t| t.inverse()) {
        Some(inverse) => outline.mapped(&inverse),
        None => outline.clone(),
    }
}

/// The numbers of a leaf without what it wears; None for a kind that has no
/// numbers of its own. An open one is closed.
fn bare(elem: &Rc<Element>) -> Option<Element> {
    let common = CommonProps::default();
    let mut e = (**elem).clone();
    match &mut e {
        Element::Rect(_) | Element::Ellipse(_) | Element::Polygon(_) => {}
        // A polyline is closed by its first point once more.
        Element::Polyline(p) => {
            if p.points.first() != p.points.last() {
                let first = p.points[0];
                p.points.push(first);
            }
        }
        Element::Path(p) => {
            p.d = closed(&p.d);
            (p.width_points, p.stroke_brush, p.stroke_brush_overrides) = (Vec::new(), None, None);
        }
        _ => return None,
    }
    *e.common_mut() = common;
    use super::element::{with_fill, with_fill_gradient, with_stroke, with_stroke_gradient};
    Some(with_fill(&with_fill_gradient(&with_stroke(&with_stroke_gradient(&e, None), None), None), None))
}

/// `d` with a `Z` behind every piece that has none.
fn closed(d: &[PathCommand]) -> Vec<PathCommand> {
    let mut out: Vec<PathCommand> = Vec::with_capacity(d.len() + 1);
    let open = |out: &[PathCommand]| !matches!(out.last(), None | Some(PathCommand::ClosePath) | Some(PathCommand::MoveTo { .. }));
    for c in d {
        if matches!(c, PathCommand::MoveTo { .. }) && open(&out) {
            out.push(PathCommand::ClosePath);
        }
        out.push(c.clone());
    }
    if open(&out) {
        out.push(PathCommand::ClosePath);
    }
    out
}
