//! The artwork on an artboard: which elements move or are copied with it, and
//! the copying (transcripts/ARTBOARD_TOOL.md §Move/Copy Artwork,
//! transcripts/ARTBOARDS.md §Menu). Used by the artboard tool's drags and by
//! Duplicate Artboards.

use std::collections::BTreeSet;
use std::rc::Rc;

use super::document::Document;
use crate::geometry::element::{clear_ids, translate_element, Element, GroupElem, LayerElem};

type Rect = (f64, f64, f64, f64);

/// Whether `inner`, the box of an element, lies wholly in `outer`, an
/// artboard. One that touches the edge does.
fn contains(outer: Rect, inner: Rect) -> bool {
    let (ox, oy, ow, oh) = outer;
    let (ix, iy, iw, ih) = inner;
    ix >= ox && iy >= oy && ix + iw <= ox + ow && iy + ih <= oy + oh
}

/// The box of the element at `path` ON THE PAGE, where the artboards are: its
/// corners through its own transform and every ancestor's, boxed.
fn box_on_page(doc: &Document, path: &[usize], elem: &Element) -> Rect {
    let own = elem.bounds();
    match super::evaluated_bounds::accumulated_transform(doc, path, true) {
        Some(t) => crate::geometry::element::aabb_through(own, &t),
        None => own,
    }
}

/// The element at `path` moved by `(dx, dy)` ON THE PAGE: the offset is turned
/// back through its whole chain of ancestors. `elem` answers a path that does
/// not resolve, which these callers never pass.
pub fn moved_on_page(doc: &Document, path: &[usize], elem: &Element, dx: f64, dy: f64) -> Element {
    super::evaluated_bounds::element_moved_on_page(doc, path, dx, dy)
        .unwrap_or_else(|| translate_element(elem, dx, dy))
}

/// Whether a mask cuts `elem`. Such a group is one thing to an artboard: its
/// leaves taken out of it would leave the mask behind, which would hide them.
fn is_masked(elem: &Element) -> bool {
    elem.common().mask.as_ref().is_some_and(|m| !m.disabled)
}

/// The paths of the elements for whose box on the page `holds` says yes. A
/// group or an inner layer that it takes is one path; else its members are
/// asked, at every depth, unless a mask cuts it.
fn carried(doc: &Document, holds: &dyn Fn(Rect) -> bool) -> BTreeSet<Vec<usize>> {
    fn walk(doc: &Document, path: &mut Vec<usize>, elem: &Element, holds: &dyn Fn(Rect) -> bool,
            out: &mut BTreeSet<Vec<usize>>) {
        if holds(box_on_page(doc, path, elem)) {
            out.insert(path.clone());
            return;
        }
        if is_masked(elem) || !matches!(elem, Element::Group(_) | Element::Layer(_)) { return; }
        for (i, child) in elem.children().unwrap_or(&[]).iter().enumerate() {
            path.push(i);
            walk(doc, path, child, holds, out);
            path.pop();
        }
    }
    let mut out = BTreeSet::new();
    for (li, layer) in doc.layers.iter().enumerate() {
        for (ci, child) in layer.children().unwrap_or(&[]).iter().enumerate() {
            walk(doc, &mut vec![li, ci], child, holds, &mut out);
        }
    }
    out
}

/// What a drag of the artboards `ids` carries: the elements that lie wholly in
/// one of them and in no other artboard.
pub fn carried_by_drag(doc: &Document, ids: &[String]) -> BTreeSet<Vec<usize>> {
    carried(doc, &|b| {
        let mut on = doc.artboards.iter().filter(|a| contains((a.x, a.y, a.width, a.height), b));
        on.next().is_some_and(|a| ids.contains(&a.id)) && on.next().is_none()
    })
}

/// What Duplicate Artboards copies with the artboard `id`: the elements that
/// lie wholly in it, whatever other artboard they lie in too.
pub fn on_artboard(doc: &Document, id: &str) -> BTreeSet<Vec<usize>> {
    match doc.artboards.iter().find(|a| a.id == id) {
        Some(a) => carried(doc, &|b| contains((a.x, a.y, a.width, a.height), b)),
        None => BTreeSet::new(),
    }
}

/// What lies wholly on any of the artboards `ids`, each element once: one whose
/// group is taken whole is in that group and is not named beside it.
pub fn on_artboards(doc: &Document, ids: &[String]) -> BTreeSet<Vec<usize>> {
    let all: BTreeSet<Vec<usize>> = ids.iter().flat_map(|id| on_artboard(doc, id)).collect();
    all.iter().filter(|p| !(1..p.len()).any(|n| all.contains(&p[..n]))).cloned().collect()
}

/// The layers with a copy of each element at `paths`, moved by `(dx, dy)` on
/// the page. The copies go to the end of the top-level layer they come from,
/// in their order, and have no ids: a copy may not wear the identity that is
/// still live on the original (REFERENCE_GRAPH.md §2.5). A container that is
/// not named, but holds one that is, is copied with those members alone.
pub fn layers_with_copies(doc: &Document, paths: &BTreeSet<Vec<usize>>, dx: f64, dy: f64) -> Vec<Element> {
    fn copy(doc: &Document, path: &mut Vec<usize>, elem: &Element, paths: &BTreeSet<Vec<usize>>,
            dx: f64, dy: f64) -> Option<Element> {
        if paths.contains(path) {
            let mut c = if dx == 0.0 && dy == 0.0 { elem.clone() } else { moved_on_page(doc, path, elem, dx, dy) };
            clear_ids(&mut c);
            return Some(c);
        }
        let mut members = |children: &[Rc<Element>]| -> Option<Vec<Rc<Element>>> {
            let mut out = Vec::new();
            for (i, child) in children.iter().enumerate() {
                path.push(i);
                out.extend(copy(doc, path, child, paths, dx, dy).map(Rc::new));
                path.pop();
            }
            (!out.is_empty()).then_some(out)
        };
        let mut c = match elem {
            Element::Group(g) => Element::Group(GroupElem { children: members(&g.children)?, ..g.clone() }),
            Element::Layer(l) => Element::Layer(LayerElem { children: members(&l.children)?, ..l.clone() }),
            _ => return None,
        };
        clear_ids(&mut c);
        Some(c)
    }
    doc.layers.iter().enumerate().map(|(li, layer)| match layer {
        Element::Layer(le) => {
            let copies = le.children.iter().enumerate()
                .filter_map(|(ci, child)| copy(doc, &mut vec![li, ci], child, paths, dx, dy).map(Rc::new));
            Element::Layer(LayerElem { children: le.children.iter().cloned().chain(copies).collect(), ..le.clone() })
        }
        other => other.clone(),
    }).collect()
}
