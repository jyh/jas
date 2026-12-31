//! Reading a drawing out of a case, and looking at it: its elements, ids, locks.

use jas_dioxus::document::document::{Document, ElementSelection};
use jas_dioxus::document::model::Model;
use jas_dioxus::document::op_apply::op_apply;
use jas_dioxus::geometry::element::{Element, PathCommand, Transform, Visibility};
use jas_dioxus::geometry::live::LiveVariant;
use jas_dioxus::geometry::test_json::read_pages_json;
use serde_json::{Value, json};
use std::collections::HashSet;

pub type Path = Vec<usize>;

/// The document that a case describes; `None` when it describes none, as may
/// happen while a case is made smaller.
pub fn build(case: &Value) -> Option<Document> {
    let elements = |list: &Value| -> Option<Vec<Element>> {
        list.as_array()?.iter().map(|e| serde_json::from_value(e.clone()).ok()).collect()
    };
    let mut doc =
        Document { layers: elements(&case["layers"])?, symbols: elements(&case["symbols"])?, ..Document::default() };
    if doc.layers.is_empty() || !doc.layers.iter().all(|l| matches!(l, Element::Layer(_))) {
        return None;
    }
    doc.selected_layer = (case["selected_layer"].as_u64()? as usize).min(doc.layers.len() - 1);
    doc.artboards.clear();
    read_pages_json(&json!({"artboards": case["artboards"]}).to_string(), &mut doc).ok()?;
    if doc.artboards.is_empty() {
        return None;
    }
    let mut model = Model::new(doc, None);
    model.begin_txn();
    for op in case["settings"].as_array()? {
        let _ = op_apply(&mut model, op);
    }
    model.commit_txn();
    let mut doc = model.document().clone();
    let paths = case["selection"].as_array()?.iter().filter_map(|p| serde_json::from_value::<Path>(p.clone()).ok());
    doc.selection = paths.filter(|p| doc.get_element(p).is_some()).map(ElementSelection::all).collect();
    // A drawing that is given holds no id twice.
    let mut seen = HashSet::new();
    ids(&doc).into_iter().all(|id| seen.insert(id)).then_some(doc)
}

pub fn as_json(element: &Element) -> Value {
    serde_json::to_value(element).unwrap_or(Value::Null)
}

// ---- the elements of a drawing ----------------------------------------------------

/// What a tree path can reach below an element.
fn below(element: &Element) -> Vec<&Element> {
    match element {
        Element::Live(LiveVariant::Transformed(t)) => vec![&t.child],
        _ => element.children().map(|c| c.iter().map(|x| &**x).collect()).unwrap_or_default(),
    }
}

/// Calls `f` for the element and all below it that has a path.
pub fn walk<'a>(element: &'a Element, path: &mut Path, f: &mut dyn FnMut(&'a Element, &[usize])) {
    f(element, path);
    for (i, child) in below(element).into_iter().enumerate() {
        path.push(i);
        walk(child, path, f);
        path.pop();
    }
}

pub fn paths(doc: &Document) -> Vec<Path> {
    let mut found = vec![];
    for (i, layer) in doc.layers.iter().enumerate() {
        walk(layer, &mut vec![i], &mut |_, p| found.push(p.to_vec()));
    }
    found
}

/// Calls `f` for the element and every part of it, operands and masks too.
pub fn each<'a>(element: &'a Element, f: &mut dyn FnMut(&'a Element)) {
    walk_down(element, true, f);
}

/// The same without what stands in masks.
pub fn each_but_masks<'a>(element: &'a Element, f: &mut dyn FnMut(&'a Element)) {
    walk_down(element, false, f);
}

fn walk_down<'a>(element: &'a Element, masks: bool, f: &mut dyn FnMut(&'a Element)) {
    f(element);
    for child in below(element) {
        walk_down(child, masks, f);
    }
    if let Element::Live(LiveVariant::CompoundShape(c)) = element {
        for operand in &c.operands {
            walk_down(operand, masks, f);
        }
    }
    if let Some(mask) = element.common().mask.as_ref().filter(|_| masks) {
        walk_down(&mask.subtree, masks, f);
    }
}

/// True when `f` holds for the element or for any part of it.
pub fn any(element: &Element, f: &dyn Fn(&Element) -> bool) -> bool {
    let mut found = false;
    each(element, &mut |e| found = found || f(e));
    found
}

/// Calls `f` for every part of the drawing, the masters too.
pub fn each_in<'a>(doc: &'a Document, f: &mut dyn FnMut(&'a Element)) {
    for element in doc.layers.iter().chain(&doc.symbols) {
        each(element, f);
    }
}
pub fn any_in(doc: &Document, f: &dyn Fn(&Element) -> bool) -> bool {
    doc.layers.iter().chain(&doc.symbols).any(|e| any(e, f))
}

pub fn ids(doc: &Document) -> Vec<String> {
    let mut found = vec![];
    each_in(doc, &mut |e| found.extend(e.common().id.clone()));
    found
}

pub fn path_of_id(doc: &Document, id: &str) -> Option<Path> {
    paths(doc).into_iter().find(|p| doc.get_element(p).is_some_and(|e| e.common().id.as_deref() == Some(id)))
}

// ---- questions about elements ---------------------------------------------------------

/// Is this true of the element at `path`, or of one it stands in?
fn itself_or_above(doc: &Document, path: &[usize], f: impl Fn(&Element) -> bool) -> bool {
    (1..=path.len()).any(|n| doc.get_element(&path[..n].to_vec()).is_some_and(&f))
}
pub fn is_locked(doc: &Document, path: &[usize]) -> bool {
    itself_or_above(doc, path, |e| e.common().locked)
}
pub fn is_hidden(doc: &Document, path: &[usize]) -> bool {
    itself_or_above(doc, path, |e| e.common().visibility == Visibility::Invisible)
}

/// Only layers and groups show in the Layers panel what they hold.
pub fn has_a_row(doc: &Document, path: &[usize]) -> bool {
    let shows = |n| doc.get_element(&path[..n].to_vec()).is_some_and(|e| e.children().is_some());
    doc.get_element(&path.to_vec()).is_some() && (1..path.len()).all(shows)
}

pub fn is_reference(element: &Element) -> bool {
    matches!(element, Element::Live(LiveVariant::Reference(_)))
}
/// Follows other elements: an instance, or a recorded element.
pub fn has_followers(doc: &Document) -> bool {
    any_in(doc, &|e| matches!(e, Element::Live(LiveVariant::Reference(_) | LiveVariant::Recorded(_))))
}

/// The ids that references point at.
pub fn targets(doc: &Document) -> HashSet<String> {
    let mut found = HashSet::new();
    each_in(doc, &mut |e| {
        if let Element::Live(LiveVariant::Reference(r)) = e {
            found.insert(r.target.0.clone());
        }
    });
    found
}

/// Some instance shows a container or a live element: what it shows changes
/// with what stands in there.
pub fn a_container_has_instances(doc: &Document) -> bool {
    let wanted = targets(doc);
    let holds = |e: &Element| e.children().is_some() || matches!(e, Element::Live(_));
    any_in(doc, &|e| holds(e) && e.common().id.as_ref().is_some_and(|id| wanted.contains(id)))
}

/// Its numbers leave digits for the rest.
fn is_in_reach(t: &Transform) -> bool {
    [t.a, t.b, t.c, t.d, t.e, t.f].iter().all(|x| x.abs() < 1e7)
}
/// Can be undone by its inverse.
fn is_tame(t: &Transform) -> bool {
    (t.a * t.d - t.b * t.c).abs() > 1e-6 && is_in_reach(t)
}
fn all_transforms(element: &Element, holds: fn(&Transform) -> bool) -> bool {
    !any(element, &|e| {
        let own = e.common().transform.is_some_and(|t| !holds(&t));
        own || match e {
            Element::Live(LiveVariant::Transformed(t)) => !holds(&t.matrix),
            Element::Live(LiveVariant::Reference(r)) => r.transform.is_some_and(|t| !holds(&t)),
            _ => false,
        }
    })
}
pub fn has_tame_transforms(element: &Element) -> bool {
    all_transforms(element, is_tame)
}
/// Something is moved, or stretched, by ten million points or more.
pub fn is_far_out(doc: &Document) -> bool {
    !doc.layers.iter().chain(&doc.symbols).all(|e| all_transforms(e, is_in_reach))
}
pub fn all_transforms_are_tame(doc: &Document) -> bool {
    doc.layers.iter().chain(&doc.symbols).all(has_tame_transforms)
}

/// Two sides of a path join the same points and lie on each other, and one of
/// them is a curve: drawn there and back, as by three clicks of the pen or by
/// the pencil, whose two curves lie on one line but have other middles.
pub fn has_a_curve_there_and_back(doc: &Document) -> bool {
    type Point = (f64, f64);
    let near = |a: Point, b: Point| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01;
    let there_and_back = |d: &[PathCommand]| {
        /// The point lies on the line from `a` to `b`, between the two.
        fn is_between(p: Point, a: Point, b: Point) -> bool {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let square = dx * dx + dy * dy;
            let along = ((p.0 - a.0) * dx + (p.1 - a.1) * dy) / square;
            let beside = ((p.0 - a.0) * dy - (p.1 - a.1) * dx).abs() / square.sqrt();
            beside < 0.01 && (-1e-3..=1.0 + 1e-3).contains(&along)
        }
        struct Side {
            ends: (Point, Point),
            middle: Point,
            is_curve: bool,
            /// All of it lies on the line between its ends.
            is_flat: bool,
        }
        let mut sides: Vec<Side> = vec![];
        let (mut start, mut at) = ((0.0, 0.0), (0.0, 0.0));
        for command in d {
            let mix = |points: &[(Point, f64)]| {
                points.iter().fold((0.0, 0.0), |sum, (p, part)| (sum.0 + p.0 * part, sum.1 + p.1 * part))
            };
            let straight = |to: Point| (to, mix(&[(at, 0.5), (to, 0.5)]), false, true);
            let (to, middle, is_curve, is_flat) = match *command {
                PathCommand::MoveTo { x, y } => {
                    (start, at) = ((x, y), (x, y));
                    continue;
                }
                PathCommand::LineTo { x, y } => straight((x, y)),
                PathCommand::ClosePath => straight(start),
                PathCommand::CurveTo { x1, y1, x2, y2, x, y } => {
                    let middle = mix(&[(at, 0.125), ((x1, y1), 0.375), ((x2, y2), 0.375), ((x, y), 0.125)]);
                    ((x, y), middle, true, is_between((x1, y1), at, (x, y)) && is_between((x2, y2), at, (x, y)))
                }
                PathCommand::QuadTo { x1, y1, x, y } => {
                    let middle = mix(&[(at, 0.25), ((x1, y1), 0.5), ((x, y), 0.25)]);
                    ((x, y), middle, true, is_between((x1, y1), at, (x, y)))
                }
                // Such a side is rare and seldom comes back; what follows it is looked at.
                PathCommand::SmoothCurveTo { x, y, .. }
                | PathCommand::SmoothQuadTo { x, y }
                | PathCommand::ArcTo { x, y, .. } => {
                    at = (x, y);
                    continue;
                }
            };
            if !near(at, to) {
                sides.push(Side { ends: (at, to), middle, is_curve, is_flat });
            }
            at = to;
        }
        sides.iter().enumerate().any(|(i, s)| {
            sides[..i].iter().any(|t| {
                let is_same = |a: (Point, Point), b: (Point, Point)| near(a.0, b.0) && near(a.1, b.1);
                (is_same(s.ends, t.ends) || is_same(s.ends, (t.ends.1, t.ends.0)))
                    && (near(s.middle, t.middle) || s.is_flat && t.is_flat)
                    && (s.is_curve || t.is_curve)
            })
        })
    };
    any_in(doc, &|e| match e {
        Element::Path(p) => there_and_back(&p.d),
        _ => false,
    })
}

// ---- the same drawing without something -------------------------------------------------

pub fn without_selection(doc: &Document) -> Document {
    let mut copy = doc.clone();
    copy.selection = vec![];
    copy.selected_layer = 0;
    copy
}

/// Live elements get {1, 0, 0, 1, 0, 0} from a move by 0 (EDITING.md), and the
/// clipboard rounds: a transform that does nothing counts as none.
pub fn without_idle_transforms(doc: &Document) -> Document {
    fn idle(t: &Option<Transform>) -> bool {
        t.is_some_and(|t| {
            let linear = [t.a - 1.0, t.b, t.c, t.d - 1.0].iter().all(|x| x.abs() < 1e-9);
            linear && t.e.abs() < 2e-4 && t.f.abs() < 2e-4
        })
    }
    fn clear(element: &mut Element) {
        let common = element.common_mut();
        if idle(&common.transform) {
            common.transform = None;
        }
        if let Some(mask) = &mut common.mask {
            if idle(&mask.unlink_transform) {
                mask.unlink_transform = None;
            }
            clear(&mut mask.subtree);
        }
        match element {
            Element::Live(LiveVariant::Transformed(t)) => clear(std::rc::Rc::make_mut(&mut t.child)),
            Element::Live(LiveVariant::CompoundShape(c)) => {
                c.operands.iter_mut().for_each(|o| clear(std::rc::Rc::make_mut(o)));
            }
            _ => {
                if let Some(children) = element.children_mut() {
                    children.iter_mut().for_each(|c| clear(std::rc::Rc::make_mut(c)));
                }
            }
        }
    }
    let mut copy = doc.clone();
    copy.layers.iter_mut().for_each(clear);
    copy
}
