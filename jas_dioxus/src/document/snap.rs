//! Smart Snapping, the drawing: what lies around that something can catch on,
//! and the box of what moves (`specification/SNAPPING.md`). The geometry is in
//! `algorithms::snapping`, the part of the tools in `tools::snapping`. Twin of
//! JasSwift `SnapLook.swift`.

use crate::algorithms::snapping::{Around, Point};
use crate::document::document::{Document, ElementPath, SelectionKind};
use crate::document::evaluated_bounds::element_box_on_page;
use crate::document::id_index::DocResolver;
use crate::document::selection_geometry::{drawn_path, reaches_in};
use crate::geometry::element::{control_points, resolved_bounds_with, Bounds, Element, Transform, Visibility};
use crate::geometry::live::LiveVariant;

/// Snapping as the app has it now; the shells put it into the model before each
/// event of the pointer. None there: it is off, or its key is held.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Snapping {
    /// From how many dots of the screen something catches.
    pub reach: f64,
    /// Measure with the line's width, as Align's Use Preview Bounds.
    pub painted: bool,
}

impl Snapping {
    /// By the settings of the app; `free` while the key is held that lets go.
    pub fn now(free: bool, painted: bool) -> Option<Self> {
        let all = crate::interpreter::preferences::current();
        let set = all.get("smart_guides")?;
        let reach = set.get("snap_threshold_px").and_then(|v| v.as_f64()).unwrap_or(8.0);
        let on = set.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true);
        (on && !free && reach > 0.0).then_some(Snapping { reach, painted })
    }

    fn leaf(&self) -> fn(&Element) -> Bounds {
        if self.painted { Element::bounds } else { Element::geometric_bounds }
    }
}

/// Left, top, right, bottom.
pub type Edges = (f64, f64, f64, f64);

fn union(a: Option<Edges>, b: Option<Edges>) -> Option<Edges> {
    match (a, b) {
        (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))),
        (a, b) => a.or(b),
    }
}

/// What the walk through the drawing needs to know.
pub struct Look<'a> {
    pub doc: &'a Document,
    /// What moves; what it holds gives nothing.
    pub moving: &'a [ElementPath],
    /// The originals stay and copies move: then they count too.
    pub copy: bool,
    /// The container that a person works in.
    pub entered: Option<&'a [usize]>,
    /// Left, top, right, bottom of the window, on the page.
    pub window: Edges,
    pub snapping: Snapping,
    /// Look for points too.
    pub points: bool,
}

/// Whether `elem` holds something hidden at any depth, a transformed element
/// seen as one thing.
fn hides_some(elem: &Element) -> bool {
    elem.children().is_some_and(|c| c.iter().any(|e| e.visibility() == Visibility::Invisible || hides_some(e)))
}

impl Look<'_> {
    /// The box of what shows of the thing at `path`, on the page.
    fn edges(&self, path: &ElementPath, elem: &Element, resolver: &DocResolver) -> Option<Edges> {
        if elem.is_group_or_layer() && hides_some(elem) {
            return elem.children()?.iter().enumerate().filter(|(_, c)| c.visibility() != Visibility::Invisible).fold(None, |all, (i, c)| {
                let mut at = path.clone();
                at.push(i);
                union(all, self.edges(&at, c, resolver))
            });
        }
        resolved_bounds_with(elem, resolver, self.snapping.leaf())?;
        let (x, y, w, h) = element_box_on_page(self.doc, path, resolver, self.snapping.leaf())?;
        [x, y, w, h].iter().all(|v| v.is_finite()).then_some((x, y, x + w, y + h))
    }

    /// The box round all that moves.
    pub fn moved(&self) -> Option<Edges> {
        let resolver = DocResolver::new(self.doc);
        self.moving.iter().filter_map(|p| Some((p, self.doc.get_element(p)?))).fold(None, |all, (p, e)| union(all, self.edges(p, e, &resolver)))
    }

    fn seen(&self, (l, t, r, b): Edges) -> bool {
        let w = self.window;
        l <= w.2 && r >= w.0 && t <= w.3 && b >= w.1
    }

    /// All that something can catch on.
    pub fn around(&self) -> Around {
        let mut out = Around::default();
        let resolver = DocResolver::new(self.doc);
        for a in &self.doc.artboards {
            let edges = (a.x, a.y, a.x + a.width, a.y + a.height);
            if self.seen(edges) {
                out.add(edges);
            }
        }
        for (i, layer) in self.doc.layers.iter().enumerate() {
            self.things(&vec![i], layer, &resolver, &mut out);
            if self.points {
                self.points_of(&vec![i], layer, None, &mut out);
            }
        }
        out
    }

    fn moves(&self, path: &[usize]) -> bool {
        self.moving.iter().any(|m| m == path)
    }

    fn things(&self, path: &ElementPath, elem: &Element, resolver: &DocResolver, out: &mut Around) {
        if elem.visibility() == Visibility::Invisible || (self.moves(path) && !self.copy) {
            return;
        }
        let inside = |p: &[usize]| p.len() > path.len() && p.starts_with(path);
        let divided = matches!(elem, Element::Layer(_))
            || self.entered.is_some_and(|e| e.starts_with(path))
            || self.moving.iter().any(|m| inside(m));
        if let (true, Some(children)) = (divided, elem.path_children()) {
            for (i, child) in children.iter().enumerate() {
                let mut at = path.clone();
                at.push(i);
                self.things(&at, child, resolver, out);
            }
            return;
        }
        if let Some(edges) = self.edges(path, elem, resolver).filter(|e| self.seen(*e)) {
            out.add(edges);
        }
    }

    /// The control points of the drawn shapes, each where it is seen.
    fn points_of(&self, path: &ElementPath, elem: &Element, frame: Option<Transform>, out: &mut Around) {
        if elem.visibility() == Visibility::Invisible {
            return;
        }
        let chosen = self.moves(path).then(|| self.doc.selection.iter().find(|es| drawn_path(self.doc, &es.path) == *path)).flatten();
        let all_move = self.moves(path) && !self.copy && !matches!(chosen.map(|es| &es.kind), Some(SelectionKind::Partial(_)));
        if all_move {
            return;
        }
        let under = |outer: Option<Transform>, inner: Option<Transform>| match (outer, inner) {
            (Some(o), Some(i)) => Some(o.multiply(&i)),
            (o, i) => o.or(i),
        };
        let goes_in = match elem {
            Element::Live(LiveVariant::Transformed(t)) => reaches_in(t),
            _ => elem.is_group_or_layer(),
        };
        if goes_in {
            let inner = under(frame, elem.child_frame_transform());
            for (i, child) in elem.path_children().unwrap_or_default().iter().enumerate() {
                let mut at = path.clone();
                at.push(i);
                self.points_of(&at, child, inner, out);
            }
            return;
        }
        if !matches!(elem, Element::Line(_) | Element::Rect(_) | Element::Ellipse(_) | Element::Polyline(_) | Element::Polygon(_) | Element::Path(_)) {
            return;
        }
        let full = under(frame, elem.transform().copied());
        for (i, (x, y)) in control_points(elem).into_iter().enumerate() {
            if !self.copy && matches!(chosen.map(|es| &es.kind), Some(SelectionKind::Partial(s)) if s.contains(i)) {
                continue;
            }
            let p: Point = full.map_or((x, y), |t| t.apply_point(x, y));
            if p.0.is_finite() && p.1.is_finite() && self.seen((p.0, p.1, p.0, p.1)) {
                out.points.push(p);
            }
        }
    }
}

/// The artboards alone, without those that move.
pub fn around_artboards(doc: &Document, moving: &[String], copy: bool, window: Edges) -> Around {
    let mut out = Around::default();
    for a in doc.artboards.iter().filter(|a| copy || !moving.contains(&a.id)) {
        let (l, t, r, b) = (a.x, a.y, a.x + a.width, a.y + a.height);
        if l <= window.2 && r >= window.0 && t <= window.3 && b >= window.1 {
            out.add((l, t, r, b));
        }
    }
    out
}

/// The box round the artboards with these ids.
pub fn artboards_box(doc: &Document, ids: &[String]) -> Option<Edges> {
    doc.artboards.iter().filter(|a| ids.contains(&a.id)).fold(None, |all, a| union(all, Some((a.x, a.y, a.x + a.width, a.y + a.height))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::document::ElementSelection;
    use crate::geometry::element::{GroupElem, LayerElem, RectElem};
    use std::rc::Rc;

    fn rect(x: f64) -> Element {
        Element::Rect(RectElem { x, y: 10.0, width: 10.0, height: 20.0, rx: 0.0, ry: 0.0, fill: None, stroke: None, common: Default::default(), fill_gradient: None, stroke_gradient: None })
    }

    fn hidden(mut e: Element) -> Element {
        e.common_mut().visibility = Visibility::Invisible;
        e
    }

    fn locked(mut e: Element) -> Element {
        e.common_mut().locked = true;
        e
    }

    fn layer(children: Vec<Element>) -> Element {
        Element::Layer(LayerElem { prints: true, children: children.into_iter().map(Rc::new).collect(), isolated_blending: false, knockout_group: false, color: None, common: Default::default() })
    }

    /// A rect at 100; a group of one at 200, one at 300 and a hidden one at 400;
    /// a hidden one at 500; and in a locked layer a locked one at 600.
    fn drawing() -> Document {
        let group = Element::Group(GroupElem {
            children: [rect(200.0), rect(300.0), hidden(rect(400.0))].into_iter().map(Rc::new).collect(),
            common: Default::default(), isolated_blending: false, knockout_group: false,
        });
        Document {
            layers: vec![layer(vec![rect(100.0), group, hidden(rect(500.0))]), locked(layer(vec![locked(rect(600.0))]))],
            artboards: vec![],
            ..Document::default()
        }
    }

    fn look<'a>(doc: &'a Document, moving: &'a [ElementPath]) -> Look<'a> {
        Look { doc, moving, copy: false, entered: None, window: (0.0, 0.0, 1000.0, 1000.0), snapping: Snapping { reach: 8.0, painted: false }, points: true }
    }

    /// The left edges of the things, and the left points.
    fn lefts(look: &Look) -> (Vec<f64>, Vec<f64>) {
        let around = look.around();
        let mut points: Vec<f64> = around.points.iter().map(|p| p.0).filter(|x| x % 100.0 == 0.0).collect();
        points.dedup();
        (around.upright.iter().step_by(3).map(|l| l.at).collect(), points)
    }

    #[test]
    fn what_is_seen_counts_and_a_group_is_one_thing() {
        let doc = drawing();
        assert_eq!(lefts(&look(&doc, &[])), (vec![100.0, 200.0, 600.0], vec![100.0, 200.0, 300.0, 600.0]));
        // The hidden member does not make the group's box wider.
        assert_eq!(look(&doc, &[]).around().upright[5].at, 310.0);
        // Out of the window nothing counts.
        let part = Look { window: (0.0, 0.0, 250.0, 1000.0), ..look(&doc, &[]) };
        assert_eq!(lefts(&part), (vec![100.0, 200.0], vec![100.0, 200.0]));
    }

    #[test]
    fn what_moves_gives_nothing_but_to_its_copy() {
        let doc = drawing();
        let first = [vec![0, 0]];
        assert_eq!(lefts(&look(&doc, &first)), (vec![200.0, 600.0], vec![200.0, 300.0, 600.0]));
        assert_eq!(lefts(&Look { copy: true, ..look(&doc, &first) }).0, vec![100.0, 200.0, 600.0]);
        assert_eq!(look(&doc, &[vec![0, 0], vec![0, 1, 1]]).moved(), Some((100.0, 10.0, 310.0, 30.0)));
        // Out of a group: its other members are things by themselves. So in one
        // that a person has entered.
        assert_eq!(lefts(&look(&doc, &[vec![0, 1, 0]])).0, vec![100.0, 300.0, 600.0]);
        assert_eq!(lefts(&Look { entered: Some(&[0, 1]), ..look(&doc, &[]) }).0, vec![100.0, 200.0, 300.0, 600.0]);
    }

    #[test]
    fn the_points_that_stay_count_and_the_shape_does_not() {
        let mut doc = drawing();
        // The two left corners are pulled.
        doc.selection = vec![ElementSelection::partial(vec![0, 0], [0, 3])];
        let moving = [vec![0, 0]];
        let around = look(&doc, &moving).around();
        let of_the_first: Vec<Point> = around.points.iter().copied().filter(|p| p.0 < 150.0).collect();
        assert_eq!(of_the_first, vec![(110.0, 10.0), (110.0, 30.0)]);
        assert!(around.upright.iter().all(|l| l.at > 150.0));
    }

    /// A group that was pulled at its box stands in a transformed element.
    #[test]
    fn the_points_in_a_pulled_group_count_where_they_are_seen() {
        let mut doc = drawing();
        let group = Element::Group(GroupElem {
            children: [rect(200.0), hidden(rect(400.0))].into_iter().map(Rc::new).collect(),
            common: Default::default(), isolated_blending: false, knockout_group: false,
        });
        let twice = Transform { a: 2.0, ..Default::default() };
        let pulled = crate::geometry::live::TransformedElem::new(Rc::new(group), twice, false);
        doc.layers = vec![layer(vec![Element::Live(LiveVariant::Transformed(pulled))])];
        assert_eq!(look(&doc, &[]).around().points, vec![(400.0, 10.0), (420.0, 10.0), (420.0, 30.0), (400.0, 30.0)]);
    }

    #[test]
    fn the_width_of_the_line_counts_only_when_it_is_asked_for() {
        let mut doc = drawing();
        let mut r = rect(100.0);
        if let Element::Rect(r) = &mut r {
            r.stroke = Some(crate::geometry::element::Stroke::new(crate::geometry::element::Color::BLACK, 4.0));
        }
        doc.layers = vec![layer(vec![r])];
        assert_eq!(look(&doc, &[]).around().upright[0].at, 100.0);
        let painted = Look { snapping: Snapping { reach: 8.0, painted: true }, ..look(&doc, &[]) };
        assert_eq!(painted.around().upright[0].at, 98.0);
    }
}
