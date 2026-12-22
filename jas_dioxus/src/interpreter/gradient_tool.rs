//! The Gradient tool on a document (`transcripts/GRADIENT_TOOL.md`): which
//! elements it edits, which handle a press takes, what a drag writes, and what
//! the overlay draws. The arithmetic of the handles is
//! [`crate::algorithms::gradient_handles`], in the space of an element's own
//! box; here points are the PAGE's, and go through the transforms of the
//! element and of what holds it.

use crate::algorithms::gradient_handles::{anew, drag, handles, hit, Handle};
use crate::document::document::{Document, ElementPath};
use crate::document::evaluated_bounds::accumulated_transform;
use crate::document::model::Model;
use crate::geometry::element::{with_fill_gradient, with_stroke_gradient, Element, Gradient, GradientType, Transform, Visibility};
use crate::painter::element_render::gradient_bbox;

type Point = (f64, f64);

/// One element that the tool edits: a leaf that can hold a gradient, with the
/// transform from its own space to the page and back.
struct Edited {
    path: ElementPath,
    elem: Element,
    to_page: Transform,
    from_page: Transform,
}

fn active(elem: &Element, fill_on_top: bool) -> Option<&Gradient> {
    if fill_on_top { elem.fill_gradient() } else { elem.stroke_gradient() }
}

fn with_active(elem: &Element, fill_on_top: bool, g: Gradient) -> Element {
    let g = Some(Box::new(g));
    if fill_on_top { with_fill_gradient(elem, g) } else { with_stroke_gradient(elem, g) }
}

/// The selected elements that the tool edits, a selected group's members among
/// them. Not a locked or a hidden one, nor what such a one holds, nor one whose
/// transform cannot be undone.
fn edited(doc: &Document, fill_on_top: bool) -> Vec<Edited> {
    fn walk(doc: &Document, path: ElementPath, fill_on_top: bool, out: &mut Vec<Edited>) {
        let Some(elem) = doc.get_element(&path) else { return };
        if elem.locked() || elem.visibility() == Visibility::Invisible {
            return;
        }
        if let Element::Group(_) | Element::Layer(_) = elem {
            for i in 0..elem.children().map_or(0, |c| c.len()) {
                walk(doc, path.iter().copied().chain([i]).collect(), fill_on_top, out);
            }
            return;
        }
        // An element that cannot hold a gradient is the same with one.
        if active(&with_active(elem, fill_on_top, Gradient::seed(None)), fill_on_top).is_none() {
            return;
        }
        let to_page = accumulated_transform(doc, &path, true).unwrap_or(Transform::IDENTITY);
        if let Some(from_page) = to_page.inverse() {
            out.push(Edited { path, elem: elem.clone(), to_page, from_page });
        }
    }
    let mut out = Vec::new();
    for es in &doc.selection {
        walk(doc, es.path.clone(), fill_on_top, &mut out);
    }
    out
}

/// The one element whose handles are shown, with its gradient.
fn target(doc: &Document, fill_on_top: bool) -> Option<(Edited, Gradient)> {
    let mut all = edited(doc, fill_on_top);
    let one = all.pop().filter(|_| all.is_empty())?;
    let g = active(&one.elem, fill_on_top)?.clone();
    Some((one, g))
}

fn places(one: &Edited, g: &Gradient) -> Vec<(Handle, Point)> {
    handles(g, gradient_bbox(&one.elem)).into_iter()
        .map(|(h, (x, y))| (h, one.to_page.apply_point(x, y))).collect()
}

/// The handle under the page point `p`, within `reach` of it on the page.
pub fn handle_at(doc: &Document, fill_on_top: bool, p: Point, reach: f64, alt: bool) -> Option<Handle> {
    let (one, g) = target(doc, fill_on_top)?;
    hit(&places(&one, &g), p, reach, alt)
}

/// Write what a drag from `press` to `p` says onto `model`, whose document is
/// as it was at the press. `handle` none: the drag began on no handle, and says
/// the gradient of every edited element anew, on its own box; a solid colour or
/// none becomes a gradient first, by the panel's promotion.
pub fn drag_to(model: &mut Model, fill_on_top: bool, handle: Option<Handle>, press: Point, p: Point, shift: bool, reach: f64) {
    let doc = model.document().clone();
    let written: Vec<(ElementPath, Element)> = match handle {
        Some(h) => {
            let Some((one, g)) = target(&doc, fill_on_top) else { return };
            // How far `reach` goes in the element's own space, whichever way.
            let scale = (one.from_page.a * one.from_page.d - one.from_page.b * one.from_page.c).abs().sqrt();
            let back = |(x, y): Point| one.from_page.apply_point(x, y);
            drag(&g, gradient_bbox(&one.elem), h, back(press), back(p), shift, reach * scale)
                .map(|g| (one.path.clone(), with_active(&one.elem, fill_on_top, g))).into_iter().collect()
        }
        None => edited(&doc, fill_on_top).iter().filter_map(|one| {
            let back = |(x, y): Point| one.from_page.apply_point(x, y);
            let g = crate::interpreter::gradient_host::member_gradient(&one.elem, fill_on_top);
            anew(&g, gradient_bbox(&one.elem), back(press), back(p), shift)
                .map(|g| (one.path.clone(), with_active(&one.elem, fill_on_top, g)))
        }).collect(),
    };
    let changed: Vec<_> = written.into_iter().filter(|(path, elem)| doc.get_element(path) != Some(elem)).collect();
    if !changed.is_empty() {
        model.edit_document(changed.into_iter().fold(doc, |d, (path, elem)| d.replace_element(&path, elem)));
    }
}

/// What the overlay draws, on the page: the handles, and a radial's oval as a
/// closed run of points.
pub struct Shown {
    pub linear: bool,
    pub places: Vec<(Handle, Point)>,
    pub oval: Vec<Point>,
}

impl Shown {
    pub fn at(&self, h: Handle) -> Option<Point> {
        self.places.iter().find(|(name, _)| *name == h).map(|(_, p)| *p)
    }
}

/// The handles of the one selected element; none when there is not one, or it
/// has no gradient that has handles.
pub fn shown(doc: &Document, fill_on_top: bool) -> Option<Shown> {
    const POINTS: usize = 72;
    let (one, g) = target(doc, fill_on_top)?;
    let own = handles(&g, gradient_bbox(&one.elem));
    let find = |h: Handle| own.iter().find(|(name, _)| *name == h).map(|(_, p)| *p);
    let oval = match (find(Handle::Center), find(Handle::First), find(Handle::Second)) {
        (Some(c), Some(u), Some(v)) => (0..POINTS).map(|i| {
            let (sin, cos) = (std::f64::consts::TAU * i as f64 / POINTS as f64).sin_cos();
            one.to_page.apply_point(c.0 + (u.0 - c.0) * cos + (v.0 - c.0) * sin, c.1 + (u.1 - c.1) * cos + (v.1 - c.1) * sin)
        }).collect(),
        _ => Vec::new(),
    };
    let places = places(&one, &g);
    (!places.is_empty()).then_some(Shown { linear: g.gtype == GradientType::Linear, places, oval })
}
