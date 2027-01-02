//! The artwork on an artboard: which elements move or are copied with it, and
//! the copying (transcripts/ARTBOARD_TOOL.md §Move/Copy Artwork,
//! transcripts/ARTBOARDS.md §Menu). Used by the artboard tool's drags and by
//! Duplicate Artboards, and by Rearrange and Convert to Artboards.

use std::collections::{BTreeMap, BTreeSet};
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

/// The paths of the elements for whose box on the page `takes` has an answer,
/// each with it. A group or an inner layer that it takes is one path; else its
/// members are asked, at every depth, unless a mask cuts it.
fn carried<T>(doc: &Document, takes: &dyn Fn(Rect) -> Option<T>) -> BTreeMap<Vec<usize>, T> {
    fn walk<T>(doc: &Document, path: &mut Vec<usize>, elem: &Element, takes: &dyn Fn(Rect) -> Option<T>,
               out: &mut BTreeMap<Vec<usize>, T>) {
        if let Some(answer) = takes(box_on_page(doc, path, elem)) {
            out.insert(path.clone(), answer);
            return;
        }
        if is_masked(elem) || !matches!(elem, Element::Group(_) | Element::Layer(_)) { return; }
        for (i, child) in elem.children().unwrap_or(&[]).iter().enumerate() {
            path.push(i);
            walk(doc, path, child, takes, out);
            path.pop();
        }
    }
    let mut out = BTreeMap::new();
    for (li, layer) in doc.layers.iter().enumerate() {
        for (ci, child) in layer.children().unwrap_or(&[]).iter().enumerate() {
            walk(doc, &mut vec![li, ci], child, takes, &mut out);
        }
    }
    out
}

/// What the artboards that `by` gives an answer for carry, when they are moved:
/// the elements that lie wholly in one of them and in no other artboard.
fn carried_with<T>(doc: &Document, by: &dyn Fn(&str) -> Option<T>) -> BTreeMap<Vec<usize>, T> {
    carried(doc, &|b| {
        let mut on = doc.artboards.iter().filter(|a| contains((a.x, a.y, a.width, a.height), b));
        let first = on.next()?;
        if on.next().is_some() { None } else { by(&first.id) }
    })
}

/// What a drag of the artboards `ids` carries.
pub fn carried_by_drag(doc: &Document, ids: &[String]) -> BTreeSet<Vec<usize>> {
    carried_with(doc, &|id| ids.iter().any(|i| i == id).then_some(())).into_keys().collect()
}

/// The document with each artboard that `by` names moved so far, and with
/// `artwork` the elements that it carries. Which these are is asked before
/// anything moves.
pub fn with_artboards_moved(doc: &Document, by: &std::collections::HashMap<String, (f64, f64)>, artwork: bool) -> Document {
    let mut out = doc.clone();
    if artwork {
        let carried = carried_with(doc, &|id| by.get(id).copied().filter(|d| *d != (0.0, 0.0)));
        let moves = super::together::Moves::on_page(doc, carried.iter().map(|(path, d)| (path, *d)));
        let mut path = Vec::new();
        out.layers = doc.layers.iter().enumerate().map(|(li, layer)| {
            path.push(li);
            let moved = with_moved(doc, &mut path, &Rc::new(layer.clone()), &carried, &moves);
            path.pop();
            Rc::unwrap_or_clone(moved)
        }).collect();
    }
    for ab in &mut out.artboards {
        let (dx, dy) = by.get(&ab.id).copied().unwrap_or_default();
        ab.x += dx;
        ab.y += dy;
    }
    out
}

/// `elem`, at `path`, with each element of `carried` in it moved on the page; an
/// instance goes no farther than its original does not already carry it.
fn with_moved(doc: &Document, path: &mut Vec<usize>, elem: &Rc<Element>,
              carried: &BTreeMap<Vec<usize>, (f64, f64)>, moves: &super::together::Moves) -> Rc<Element> {
    if let Some(&(dx, dy)) = carried.get(path) {
        let mut moved = moved_on_page(doc, path, elem, dx, dy);
        moves.settle(&mut moved);
        return Rc::new(moved);
    }
    let mut inside = |children: &[Rc<Element>]| children.iter().enumerate().map(|(i, child)| {
        path.push(i);
        let out = with_moved(doc, path, child, carried, moves);
        path.pop();
        out
    }).collect();
    match elem.as_ref() {
        Element::Group(g) => Rc::new(Element::Group(GroupElem { children: inside(&g.children), ..g.clone() })),
        Element::Layer(l) => Rc::new(Element::Layer(LayerElem { children: inside(&l.children), ..l.clone() })),
        _ => Rc::clone(elem),
    }
}

/// What Convert to Artboards turns into artboards, from the undermost up, each
/// with its painted box on the page: the selected elements that stand in no
/// other selected one. Passed over are layers, what is locked, itself or by what
/// it stands in, and what has no width or no height.
pub fn convertible(doc: &Document) -> Vec<(Vec<usize>, Rect)> {
    let layer = |p: &Vec<usize>| matches!(doc.get_element(p), None | Some(Element::Layer(_)));
    let all: BTreeSet<Vec<usize>> = doc.selection.iter().map(|s| doc.deletion_target(&s.path)).filter(|p| !layer(p)).collect();
    all.iter().filter(|p| !(1..p.len()).any(|n| all.contains(&p[..n])))
        .filter_map(|p| {
            if (1..=p.len()).any(|n| doc.get_element(&p[..n].to_vec()).is_some_and(|e| e.common().locked)) { return None; }
            let b = box_on_page(doc, p, doc.get_element(p)?);
            (b.2 > 0.0 && b.3 > 0.0).then(|| (p.clone(), b))
        })
        .collect()
}

/// What Duplicate Artboards copies with the artboard `id`: the elements that
/// lie wholly in it, whatever other artboard they lie in too.
pub fn on_artboard(doc: &Document, id: &str) -> BTreeSet<Vec<usize>> {
    match doc.artboards.iter().find(|a| a.id == id) {
        Some(a) => carried(doc, &|b| contains((a.x, a.y, a.width, a.height), b).then_some(())).into_keys().collect(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::document::ElementSelection;

    /// A layer inside a layer is passed over like any other, and hides nothing
    /// that is selected inside it. The Mac's `aLayerInALayerIsNoArtboard`.
    #[test]
    fn a_layer_in_a_layer_is_no_artboard() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" viewBox="0 0 99 99">
            <g inkscape:groupmode="layer" inkscape:label="Out"><rect x="1" y="2" width="3" height="4"/>
            <g inkscape:groupmode="layer" inkscape:label="In"><rect x="10" y="20" width="30" height="40"/></g></g></svg>"#;
        let mut doc = crate::geometry::svg::svg_to_document(svg);
        assert!(matches!(doc.get_element(&vec![0, 1]), Some(Element::Layer(_))), "the control: a layer in a layer");
        doc.selection = vec![ElementSelection::all(vec![0, 1]), ElementSelection::all(vec![0, 1, 0])];
        assert_eq!(convertible(&doc).into_iter().map(|c| c.0).collect::<Vec<_>>(), vec![vec![0, 1, 0]]);
    }
}
