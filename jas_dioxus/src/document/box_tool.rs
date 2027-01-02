//! The box with handles on a document (`specification/BOX.md`): where it lies
//! round the selection, what a pull and a turn write, and the two commands that
//! go back, Restore Drawn Shape and Reset Bounding Box. The arithmetic of the
//! box is [`crate::algorithms::box_handles`]. Twin: JasSwift `BoxTool.swift`.
//!
//! A pulled or turned element stands in a transformed element that keeps
//! strokes. Its `matrix` holds the pulls, its own transform the turns and the
//! moves: so a gradient turns with its shape, and one drawn shape has one
//! wrapper however often it is pulled.

use std::rc::Rc;

use crate::algorithms::box_handles::HandleBox;
use crate::algorithms::gradient_remap::kept_in_place;
use crate::document::controller::selection_to_ids;
use crate::document::document::{Document, ElementPath, ElementSelection, SelectionKind};
use crate::document::evaluated_bounds::{accumulated_transform, element_box_on_page};
use crate::document::id_index::DocResolver;
use crate::document::model::Model;
use crate::document::selection_geometry::wrapper_path;
use crate::document::op_apply::{op_apply, page_matrix_in_parent, scale_elem_corners, PathRemap};
use crate::geometry::element::{
    resolved_bounds_with, translate_element, with_fill_gradient, with_stroke_gradient, BlendMode, CommonProps, Element, PathCommand,
    PathElem, Transform,
};
use crate::geometry::live::{LiveVariant, TransformedElem};
use crate::geometry::transformed::{keeps_its_operation, map_element_geometry, wearing};
use crate::painter::element_render::gradient_bbox;

/// The box round the selection, and the text whose frame it is, when that alone
/// is selected.
#[derive(Debug, Clone, PartialEq)]
pub struct Boxed {
    pub shape: HandleBox,
    pub frame: Option<ElementPath>,
}

/// What the box takes hold of: the selected elements, for a layer its children,
/// for a shape in a transformed element (one of its points is selected) that one,
/// without what is locked or stands in something locked.
pub fn held(doc: &Document) -> Vec<ElementPath> {
    let mut out: Vec<ElementPath> = Vec::new();
    for es in &doc.selection {
        let children = if es.path.len() == 1 { doc.get_element(&es.path).and_then(|l| l.children()).map_or(0, |c| c.len()) } else { 0 };
        let of_it = if es.path.len() == 1 { (0..children).map(|i| vec![es.path[0], i]).collect() } else { vec![wrapper_path(doc, &es.path)] };
        for path in of_it {
            if doc.get_element(&path).is_some() && !doc.effective_locked(&path) {
                out.push(path);
            }
        }
    }
    uncovered(out)
}

/// Without what is in there twice, itself or by what it stands in.
fn uncovered(paths: Vec<ElementPath>) -> Vec<ElementPath> {
    let mut out: Vec<ElementPath> = Vec::new();
    for (i, p) in paths.iter().enumerate() {
        let covered = paths.iter().enumerate().any(|(j, q)| p.starts_with(q) && (q.len() < p.len() || j < i));
        if !covered {
            out.push(p.clone());
        }
    }
    out
}

/// The six numbers of a box's transform and its rectangle, as the tool keeps
/// them for the overlay while a drag goes on.
pub type Shown = [f64; 10];

fn shown(b: &HandleBox, m: &Transform) -> Shown {
    let (t, (x, y, w, h)) = (m.multiply(&b.to_page), b.rect);
    [t.a, t.b, t.c, t.d, t.e, t.f, x, y, w, h]
}

/// What a drag that took hold of `hit` (a square's name, or `turn`) at `press`
/// and is at `p` does, onto the document as it was at the press; and how the box
/// lies now. A turn with `alt` leaves the originals and turns copies.
pub fn drag(model: &mut Model, hit: &str, press: (f64, f64), p: (f64, f64), shift: bool, alt: bool) -> Option<Shown> {
    let Boxed { shape, frame } = boxed(model.document())?;
    let still = shown(&shape, &Transform::IDENTITY);
    let op = |m: &Transform| serde_json::json!({ "op": "transform_box", "matrix": [m.a, m.b, m.c, m.d, m.e, m.f] });
    if hit == "turn" {
        let c = shape.at((0.5, 0.5));
        let angle = crate::interpreter::effects::drag_to_rotate_angle(press.0, press.1, p.0, p.1, c.0, c.1, shift);
        if angle.abs() < 1e-9 {
            return Some(still);
        }
        if alt {
            let _ = op_apply(model, &serde_json::json!({ "op": "copy_selection", "dx": 0.0, "dy": 0.0 }));
        }
        let m = crate::algorithms::transform_apply::rotate_matrix(angle, c.0, c.1);
        let _ = op_apply(model, &op(&m));
        return Some(shown(&shape, &m));
    }
    let pull = shape.pull(hit, press, p, shift, alt, frame.is_some())?;
    let m = shape.pulled(&pull);
    if let Some(path) = frame {
        let ((x, y, w, h), (cx, cy)) = (shape.rect, pull.still);
        let op = serde_json::json!({
            "op": "set_text_frame", "path": path,
            "x": cx + (x - cx) * pull.sx, "y": cy + (y - cy) * pull.sy, "width": w * pull.sx, "height": h * pull.sy,
        });
        if (pull.sx, pull.sy) != (1.0, 1.0) {
            let _ = op_apply(model, &op);
        }
    } else {
        let _ = op_apply(model, &op(&m));
    }
    Some(shown(&shape, &m))
}

/// The first child that is no transformed element, and what carries its numbers
/// to the parent of `elem`: every matrix and every transform on the way.
fn drawn(elem: &Element) -> (&Element, Transform) {
    let mut through = elem.transform().copied().unwrap_or_default();
    let mut at = elem;
    while let Element::Live(LiveVariant::Transformed(t)) = at {
        through = through.multiply(&t.child_to_wrapper());
        at = &t.child;
    }
    (at, through)
}

fn long(x: f64, y: f64) -> f64 {
    x.hypot(y)
}

/// Whether `t` keeps right angles, within 1e-6 of the lengths, and can be undone.
fn keeps_right_angles(t: &Transform) -> bool {
    let (p, q) = (long(t.a, t.b), long(t.c, t.d));
    t.inverse().is_some() && p > 0.0 && q > 0.0 && (t.a * t.c + t.b * t.d).abs() <= 1e-6 * p * q
}

/// The box with handles; none when nothing is selected that could be pulled, or
/// it has no size.
pub fn boxed(doc: &Document) -> Option<Boxed> {
    let paths = held(doc);
    let resolver = DocResolver::new(doc);
    let sized = |(_, _, w, h): (f64, f64, f64, f64)| w > 0.0 || h > 0.0;
    if let [path] = &paths[..] {
        let (shape, own) = drawn(doc.get_element(path)?);
        let around = accumulated_transform(doc, path, false).unwrap_or_default();
        let to_page = around.multiply(&own);
        if keeps_right_angles(&to_page) {
            let rect = resolved_bounds_with(shape, &resolver, Element::geometric_bounds).filter(|r| sized(*r))?;
            let frame = matches!(shape, Element::Text(t) if t.is_area_text()).then(|| path.clone());
            return Some(Boxed { shape: HandleBox { to_page, rect }, frame });
        }
    }
    let mut all: Option<(f64, f64, f64, f64)> = None;
    for path in &paths {
        // What shows nothing has no place.
        if resolved_bounds_with(doc.get_element(path)?, &resolver, Element::geometric_bounds).is_none() {
            continue;
        }
        let Some((x, y, w, h)) = element_box_on_page(doc, path, &resolver, Element::geometric_bounds) else { continue };
        all = Some(all.map_or((x, y, x + w, y + h), |(l, t, r, b)| (l.min(x), t.min(y), r.max(x + w), b.max(y + h))));
    }
    let (l, t, r, b) = all?;
    let rect = (l, t, r - l, b - t);
    sized(rect).then_some(Boxed { shape: HandleBox { to_page: Transform::IDENTITY, rect }, frame: None })
}

/// `t` with what is only the rest of a rounding taken out of its turn, so that a
/// rect that is only made longer stays one.
fn plain(t: Transform) -> Transform {
    let least = 1e-12 * t.a.abs().max(t.d.abs());
    let zero = |v: f64| if v.abs() <= least { 0.0 } else { v };
    Transform { b: zero(t.b), c: zero(t.c), ..t }
}

/// Whether `t` keeps every length: a move, a turn, a mirror.
fn is_rigid(t: &Transform) -> bool {
    let near = |x: f64, y: f64| (x - y).abs() < 1e-9;
    near(long(t.a, t.b), 1.0) && near(long(t.c, t.d), 1.0) && near(t.a * t.c + t.b * t.d, 0.0)
}

/// `elem` under `m`, a transform of its parent's coordinates, as a pull or a
/// turn of the box writes it. `true`: in a new wrapper.
fn under(elem: Element, m: &Transform) -> (Element, bool) {
    let turn = is_rigid(m);
    // The first two columns of what the element's numbers go through, before
    // and after: by as much as each got longer, the radii get shorter.
    let own = drawn(&elem).1;
    let longer = |v: (f64, f64)| {
        let (was, is) = (long(v.0, v.1), long(m.a * v.0 + m.c * v.1, m.b * v.0 + m.d * v.1));
        if was > 0.0 && is > 0.0 { was / is } else { 1.0 }
    };
    let corners = (longer((own.a, own.b)), longer((own.c, own.d)));
    let joins = match &elem {
        Element::Live(LiveVariant::Transformed(t)) => {
            // A linked mask grows with the element, so a pull goes round both.
            turn || !t.scale_strokes && t.common.mask.as_deref().is_none_or(|k| !k.linked)
                && t.common.transform.is_none_or(|w| w.inverse().is_some())
        }
        _ => false,
    };
    let mut t = match elem {
        Element::Live(LiveVariant::Transformed(t)) if joins => t,
        mut child => {
            let id = child.common_mut().id.take();
            let own = child.transform().copied().unwrap_or_default();
            let mut t = TransformedElem::new(Rc::new(child), Transform::IDENTITY, false);
            t.common.id = id;
            if (own.b != 0.0 || own.c != 0.0) && keeps_right_angles(&own) {
                // A child that is turned already: the wrapper wears the turn and
                // takes it out of the child's, so that a gradient lies as it did.
                let (p, q) = (long(own.a, own.b), long(own.c, own.d));
                let turn = Transform { a: own.a / p, b: own.b / p, c: own.c / q, d: own.d / q, e: own.e, f: own.f };
                t.matrix = turn.inverse().unwrap_or_default();
                t.common.transform = Some(turn);
            }
            t
        }
    };
    if turn {
        t.common.transform = Some(t.common.transform.map_or(*m, |w| m.multiply(&w)));
    } else {
        // Inside the wrapper's own transform, which keeps its turn.
        let w = t.common.transform.unwrap_or_default();
        let mut pull = plain(w.inverse().unwrap_or_default().multiply(&m.multiply(&w)));
        if pull.b == 0.0 && pull.c == 0.0 && (pull.a < 0.0 || pull.d < 0.0) {
            // A mirror is a turn over: a gradient turns over with its shape.
            let over = Transform { a: pull.a.signum(), b: 0.0, c: 0.0, d: pull.d.signum(), e: 0.0, f: 0.0 };
            pull = over.multiply(&pull);
            t.common.transform = Some(w.multiply(&over));
        }
        t.matrix = pull.multiply(&t.matrix);
        // The Scale tool may have put a wrapper of its own round the shape.
        let mut shape = Rc::make_mut(&mut t.child);
        while let Element::Live(LiveVariant::Transformed(inner)) = shape {
            shape = Rc::make_mut(&mut inner.child);
        }
        scale_elem_corners(shape, corners.0, corners.1);
    }
    (Element::Live(LiveVariant::Transformed(t)), !joins)
}

/// Write `new` for the elements at `paths`, the selection taking them whole.
fn write(model: &mut Model, new: Vec<(ElementPath, Element, Vec<PathRemap>)>) -> Vec<String> {
    let targets = selection_to_ids(model.document());
    let mut doc = model.document().clone();
    let (mut steps, mut paths) = (Vec::new(), Vec::new());
    for (path, elem, remap) in new {
        doc = doc.replace_element(&path, elem);
        steps.extend(remap);
        paths.push(path);
    }
    // A point that was chosen in one of them stays chosen in the same shape.
    let now = PathRemap::Sequence(steps.clone());
    doc.selection = doc.selection.iter().filter_map(|es| {
        if paths.contains(&es.path) {
            return Some(ElementSelection::all(es.path.clone()));
        }
        let path = now.map_path(&es.path)?;
        doc.get_element(&path)?;
        let was = model.document().get_element(&es.path).map(std::mem::discriminant);
        let same = was == doc.get_element(&path).map(std::mem::discriminant);
        Some(if same { ElementSelection { path, kind: es.kind.clone() } } else { ElementSelection::all(path) })
    }).collect();
    if steps.is_empty() { model.edit_document(doc) } else { model.edit_document_with_remap(doc, PathRemap::Sequence(steps)) }
    targets
}

/// `transform_box`: a pull or a turn of the box, `m` on the page, on all that it
/// holds. None for a matrix that changes nothing.
pub fn transform_box(model: &mut Model, m: &Transform) -> Option<Vec<String>> {
    let near = |x: f64, y: f64| (x - y).abs() < 1e-9;
    if near(m.a, 1.0) && near(m.b, 0.0) && near(m.c, 0.0) && near(m.d, 1.0) && near(m.e, 0.0) && near(m.f, 0.0) {
        return None;
    }
    let doc = model.document().clone();
    let new: Vec<_> = held(&doc).into_iter().filter_map(|path| {
        let (elem, wrapped) = under(doc.get_element(&path)?.clone(), &page_matrix_in_parent(&doc, &path, m));
        let steps = if wrapped { vec![PathRemap::RewrapGroup { path: path.clone(), child_count: 1 }] } else { Vec::new() };
        Some((path, elem, steps))
    }).collect();
    if new.is_empty() { None } else { Some(write(model, new)) }
}

/// `set_text_frame`: the frame of the text at `path`, or of the one that the
/// transformed element there holds, in its own numbers. False when there is no
/// text with a frame.
pub fn set_text_frame(model: &mut Model, path: &ElementPath, frame: (f64, f64, f64, f64)) -> bool {
    fn with(elem: &Element, (x, y, width, height): (f64, f64, f64, f64)) -> Option<Element> {
        match elem {
            Element::Text(t) if t.is_area_text() => {
                let mut t = t.clone();
                (t.x, t.y, t.width, t.height) = (x, y, width, height);
                Some(Element::Text(t))
            }
            Element::Live(LiveVariant::Transformed(t)) => {
                let child = Rc::new(with(&t.child, (x, y, width, height))?);
                Some(Element::Live(LiveVariant::Transformed(TransformedElem { child, ..t.clone() })))
            }
            _ => None,
        }
    }
    let doc = model.document();
    let Some(elem) = doc.get_element(path).and_then(|e| with(e, frame)) else { return false };
    model.edit_document(doc.replace_element(path, elem));
    true
}

/// The outermost transformed elements in the selection, also in selected groups
/// and layers, and not what is locked. Topmost first, so that one can be
/// replaced without moving the next.
fn transformed(doc: &Document) -> Vec<ElementPath> {
    fn walk(elem: &Element, path: ElementPath, out: &mut Vec<ElementPath>) {
        if elem.locked() {
            return;
        }
        match elem {
            Element::Live(LiveVariant::Transformed(_)) => out.push(path),
            Element::Group(_) | Element::Layer(_) => {
                for (i, c) in elem.children().unwrap_or(&[]).iter().enumerate() {
                    walk(c, path.iter().copied().chain([i]).collect(), out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for es in &doc.selection {
        let path = wrapper_path(doc, &es.path);
        if let Some(elem) = doc.get_element(&path).filter(|_| !doc.effective_locked(&path)) {
            walk(elem, path, &mut out);
        }
    }
    let mut out = uncovered(out);
    out.sort();
    out.reverse();
    out
}

/// Whether Restore Drawn Shape would do something.
pub fn has_drawn_shape(doc: &Document) -> bool {
    !transformed(doc).is_empty()
}

/// Whether `worn` needs a group round what takes the wrapper's place: the rule
/// of [`wearing`], which the paths have to follow.
fn wears_a_group(worn: &CommonProps, mode: BlendMode) -> bool {
    worn.mask.is_some() || mode != BlendMode::Normal && (worn.opacity < 1.0 || worn.mode != BlendMode::Normal)
}

/// What a wrapper under `above` wore, without its transform, and its mask where
/// it was seen.
fn unmoved(worn: &CommonProps, above: &Transform) -> CommonProps {
    let mut out = CommonProps { transform: None, ..worn.clone() };
    if let Some(mask) = out.mask.as_deref_mut() {
        if mask.linked {
            let there = above.multiply(&worn.transform.unwrap_or_default());
            if there != Transform::IDENTITY {
                let own = mask.subtree.common_mut();
                own.transform = Some(own.transform.map_or(there, |t| there.multiply(&t)));
            }
        } else {
            mask.unlink_transform = Some(above.multiply(&mask.unlink_transform.unwrap_or_default()));
        }
    }
    out
}

/// `t`'s drawn shape, wearing what the wrappers wore, with its middle where it
/// was seen; and how the paths follow.
fn restored(t: &TransformedElem, path: &ElementPath, doc: &Document) -> (Element, Vec<PathRemap>) {
    let whole = Element::Live(LiveVariant::Transformed(t.clone()));
    let (shape, through) = drawn(&whole);
    let before = shape.transform().copied().unwrap_or_default();
    let mut out = shape.clone();
    // A radius keeps the size that it shows.
    let grown = |a: (f64, f64), b: (f64, f64)| if long(b.0, b.1) > 0.0 { long(a.0, a.1) / long(b.0, b.1) } else { 1.0 };
    scale_elem_corners(&mut out, grown((through.a, through.b), (before.a, before.b)), grown((through.c, through.d), (before.c, before.d)));
    if let Some((x, y, w, h)) = resolved_bounds_with(shape, &DocResolver::new(doc), Element::geometric_bounds) {
        let middle = (x + w / 2.0, y + h / 2.0);
        let (is, was) = (through.apply_point(middle.0, middle.1), before.apply_point(middle.0, middle.1));
        out = translate_element(&out, is.0 - was.0, is.1 - was.1);
    }
    // What each wrapper wore, and what lay above it.
    let (mut worn, mut at, mut next) = (Vec::new(), path.clone(), Some(t));
    let mut above = Transform::IDENTITY;
    while let Some(u) = next {
        worn.push(unmoved(&u.common, &above));
        above = above.multiply(&u.common.transform.unwrap_or_default()).multiply(&u.matrix);
        next = if let Element::Live(LiveVariant::Transformed(v)) = &*u.child { Some(v) } else { None };
    }
    at.extend(std::iter::repeat_n(0, worn.len() - 1));
    let mut steps = Vec::new();
    for common in worn.iter().rev() {
        if !wears_a_group(common, out.common().mode) {
            steps.push(PathRemap::UnpackGroup { path: at.clone(), child_count: 1 });
        }
        out = wearing(common, out);
        at.pop();
    }
    (out, steps)
}

/// `restore_drawn_shape`: every transformed element that is selected, also in a
/// selected group, gives its place to the shape that was drawn. None when there
/// is none.
pub fn restore_drawn_shape(model: &mut Model) -> Option<Vec<String>> {
    let doc = model.document().clone();
    let new: Vec<_> = transformed(&doc).into_iter().filter_map(|path| match doc.get_element(&path) {
        Some(Element::Live(LiveVariant::Transformed(t))) => {
            let (elem, steps) = restored(t, &path, &doc);
            Some((path, elem, steps))
        }
        _ => None,
    }).collect();
    if new.is_empty() { None } else { Some(write(model, new)) }
}

/// `elem` with the turn of its box worked into its numbers, looking as it did;
/// none when its box is upright in its parent, or its numbers cannot hold it.
fn upright(elem: &Element) -> Option<Element> {
    let (shape, through) = drawn(elem);
    let turned = |t: &Transform| t.b.abs() + t.c.abs() > 1e-9 * (long(t.a, t.b) + long(t.c, t.d));
    if !keeps_right_angles(&through) || !turned(&through) || keeps_its_operation(shape) {
        return None;
    }
    let mut flat = elem.clone();
    while let Element::Live(LiveVariant::Transformed(t)) = &flat {
        let next = t.released();
        // A mask or a mode asked for a group round it: that holds no turn.
        if matches!(next, Element::Group(_)) {
            return None;
        }
        flat = next;
    }
    // A brush lies along the page's directions and would change its look.
    match &flat {
        Element::Rect(_) | Element::Ellipse(_) | Element::Line(_) | Element::Polyline(_) | Element::Polygon(_) => {}
        Element::Path(p) if p.stroke_brush.is_none() => {}
        _ => return None,
    }
    let Some(m) = flat.transform().copied() else { return Some(flat) };
    // An uneven scale draws the line uneven, which no number can say.
    let even = (long(m.a, m.b) - long(m.c, m.d)).abs() <= 1e-9 * long(m.a, m.b) && keeps_right_angles(&m);
    if flat.stroke().is_some() && !even {
        return None;
    }
    let old = gradient_bbox(&flat);
    let round = match &flat {
        // An ellipse holds its turn in a transform, and its box would stay
        // turned: it becomes the path that it is.
        Element::Ellipse(e) => {
            let half = |x: f64| PathCommand::ArcTo { rx: e.rx, ry: e.ry, x_rotation: 0.0, large_arc: false, sweep: true, x, y: e.cy };
            Some(Element::Path(PathElem {
                d: vec![PathCommand::MoveTo { x: e.cx + e.rx, y: e.cy }, half(e.cx - e.rx), half(e.cx + e.rx), PathCommand::ClosePath],
                fill: e.fill,
                stroke: e.stroke,
                width_points: Vec::new(),
                common: e.common.clone(),
                fill_gradient: e.fill_gradient.clone(),
                stroke_gradient: e.stroke_gradient.clone(),
                fill_rule: Default::default(),
                stroke_brush: None,
                stroke_brush_overrides: None,
            }))
        }
        _ => None,
    };
    let mut out = map_element_geometry(round.as_ref().unwrap_or(&flat), &Transform::IDENTITY);
    let new = gradient_bbox(&out);
    if let Some(g) = flat.fill_gradient() {
        out = with_fill_gradient(&out, Some(Box::new(kept_in_place(g, old, new, Some(m)))));
    }
    if let Some(g) = flat.stroke_gradient() {
        out = with_stroke_gradient(&out, Some(Box::new(kept_in_place(g, old, new, Some(m)))));
    }
    Some(out)
}

/// Whether Reset Bounding Box would do something.
pub fn has_turned_box(doc: &Document) -> bool {
    held(doc).iter().any(|p| doc.get_element(p).is_some_and(|e| upright(e).is_some()))
}

/// `reset_box`: the box of each selected element upright, and the drawing as it
/// was. None when none can be made so.
pub fn reset_box(model: &mut Model) -> Option<Vec<String>> {
    let doc = model.document().clone();
    let new: Vec<_> = held(&doc).into_iter().filter_map(|path| {
        let (mut elem, mut deep) = (doc.get_element(&path)?, 0);
        let new = upright(elem)?;
        while let Element::Live(LiveVariant::Transformed(t)) = elem {
            (elem, deep) = (&t.child, deep + 1);
        }
        let steps = (0..deep).rev().map(|n| PathRemap::UnpackGroup {
            path: path.iter().copied().chain(std::iter::repeat_n(0, n)).collect(), child_count: 1 }).collect();
        Some((path, new, steps))
    }).collect();
    if new.is_empty() { None } else { Some(write(model, new)) }
}
