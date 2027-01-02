//! The selection highlight's GEOMETRY: where each control-point square goes
//! and how much to counter-scale the outline pen. Pure functions of the
//! document, moved here from the web-only `canvas::render` (re-exported there)
//! so the native frame draws the same squares the web canvas does -- the same
//! move `evaluated_bounds` made for the same reason.

use crate::document::document::{Document, ElementSelection, Selection};
use crate::geometry::element::{control_points, control_points_with, Element, Transform};
use crate::geometry::live::{ElementResolver, LiveVariant, TransformedElem};
use crate::tool_consts::HANDLE_DRAW_SIZE;

/// Document-space control-point handle rects `(x, y, w, h)` for the element
/// at `path`.
///
/// Each rect is centered at the element-transformed control point and is a
/// constant `HANDLE_DRAW_SIZE` square, so an element's transform MOVES the
/// handles but never SCALES the handle glyphs (they stay a fixed grab size).
/// Returns `[]` for containers (Group / Layer) and Text / TextPath, which
/// carry no control-point squares (mirrors the in-transform overlay draw).
/// The caller draws these under the VIEW (pan/zoom) transform only, NOT the
/// element transform. Mirrors the Python reference `selection_handle_rects`.
/// This is the picture at zoom 1; a drawing caller uses
/// [`selection_handle_rects_at_zoom`].
pub fn selection_handle_rects(
    doc: &Document,
    path: &[usize],
) -> Vec<(f64, f64, f64, f64)> {
    selection_handle_rects_at_zoom(doc, path, 1.0, &crate::document::id_index::DocResolver::new(doc))
}

/// [`selection_handle_rects`] for a view at `zoom`: the squares are a FIXED
/// SCREEN SIZE (the Captain's ruling, 10-30 Windows feel sitting, finding 9).
/// The caller draws them under the view transform, so each is
/// `HANDLE_DRAW_SIZE / zoom` document units and shows as `HANDLE_DRAW_SIZE`
/// pixels at every zoom; the centres do not move. A non-positive (or NaN)
/// zoom is not a view and draws at zoom 1. `resolver` is the caller's, one for
/// the whole selection: an index for each element of it took the square of the
/// drawing's size on every repaint after Select All (row 566).
pub fn selection_handle_rects_at_zoom(
    doc: &Document,
    path: &[usize],
    zoom: f64,
    resolver: &dyn crate::geometry::live::ElementResolver,
) -> Vec<(f64, f64, f64, f64)> {
    let size = HANDLE_DRAW_SIZE / handle_zoom(zoom);
    if path.is_empty() {
        return Vec::new();
    }
    // Resolve the element + collect ancestor transforms (outermost first):
    // the root layer, then each intervening group on the path.
    let mut node = match doc.layers.get(path[0]) {
        Some(n) => n,
        None => return Vec::new(),
    };
    let mut ancestors: Vec<Option<Transform>> = Vec::new();
    if path.len() > 1 {
        ancestors.push(node.child_frame_transform()); // layer
        for &idx in &path[1..path.len() - 1] {
            node = match node.path_children().and_then(|c| c.get(idx)) {
                Some(n) => n,
                None => return Vec::new(),
            };
            ancestors.push(node.child_frame_transform());
        }
        node = match node.path_children().and_then(|c| c.get(path[path.len() - 1])) {
            Some(n) => n,
            None => return Vec::new(),
        };
    }
    let elem = node;
    if matches!(
        elem,
        Element::Text(_) | Element::TextPath(_) | Element::Group(_) | Element::Layer(_)
    ) {
        return Vec::new();
    }
    // Apply transforms innermost-first: the element's own transform, then each
    // ancestor outward (layer last) — matching the rendered combined CTM.
    let mut chain: Vec<Transform> = Vec::new();
    if let Some(t) = elem.transform() {
        chain.push(*t);
    }
    for t in ancestors.iter().rev() {
        if let Some(t) = t {
            chain.push(*t);
        }
    }
    let half = size / 2.0;
    // RESOLVED: a symbol instance measures its TARGET, so the resolver-less
    // `control_points` collapsed its four corners onto the document origin —
    // the selection BOX resolved (it goes through `element_evaluated_bbox`)
    // while its handles sat in the corner of the canvas.
    mark_points(elem, resolver)
        .into_iter()
        .map(|(mut px, mut py)| {
            for t in &chain {
                let (nx, ny) = t.apply_point(px, py);
                px = nx;
                py = ny;
            }
            (px - half, py - half, size, size)
        })
        .collect()
}

/// Where the squares of `elem` stand, in its own coordinates: its control
/// points, and for a transformed element round a drawn shape the shape's, so that
/// a shape that was pulled keeps its marks on its points.
fn mark_points(elem: &Element, resolver: &dyn ElementResolver) -> Vec<(f64, f64)> {
    let (mut shape, mut through) = (elem, Transform::IDENTITY);
    while let Element::Live(LiveVariant::Transformed(t)) = shape
        && reaches_in(t)
    {
        through = through.multiply(&t.child_to_wrapper());
        shape = &t.child;
    }
    match shape {
        Element::Line(_) | Element::Rect(_) | Element::Ellipse(_) | Element::Polyline(_) | Element::Polygon(_) | Element::Path(_) => {
            control_points(shape).into_iter().map(|(x, y)| through.apply_point(x, y)).collect()
        }
        _ => control_points_with(elem, resolver),
    }
}

/// Whether the tools that choose single points go through `t` to what it holds:
/// when that is a drawn shape, a text or a group, and a move can be turned back
/// through it. Round an instance or another live element, and pressed flat, it
/// is one element with the four corners of its box.
pub fn reaches_in(t: &TransformedElem) -> bool {
    if t.common.transform.unwrap_or_default().multiply(&t.matrix).inverse().is_none() {
        return false;
    }
    match &*t.child {
        Element::Live(LiveVariant::Transformed(inner)) => reaches_in(inner),
        Element::Live(_) => false,
        _ => true,
    }
}

/// The path of what the transformed elements at `path` hold: the first thing
/// down from there that is none, or `path` itself. It stops where the tools do
/// not go through ([`reaches_in`]).
pub fn drawn_path(doc: &Document, path: &[usize]) -> Vec<usize> {
    let mut at = path.to_vec();
    let mut elem = doc.get_element(&at);
    while let Some(Element::Live(LiveVariant::Transformed(t))) = elem {
        if !reaches_in(t) {
            break;
        }
        at.push(0);
        elem = Some(&t.child);
    }
    at
}

/// `selection` for a Shift press or marquee that met the elements at `met`: an
/// entry of a transformed element that holds one of them becomes that one's, so
/// that its points can be toggled. All other entries stay as they are.
pub fn reaching_in(doc: &Document, selection: &Selection, met: &[Vec<usize>]) -> Selection {
    selection.iter().map(|es| {
        let path = drawn_path(doc, &es.path);
        if met.contains(&path) { ElementSelection { path, kind: es.kind.clone() } } else { es.clone() }
    }).collect()
}

/// The other way: the outermost transformed element whose drawn shape stands at
/// `path`, or `path` itself.
pub fn wrapper_path(doc: &Document, path: &[usize]) -> Vec<usize> {
    let mut at = path.to_vec();
    while at.len() > 1
        && matches!(doc.get_element(&at[..at.len() - 1].to_vec()), Some(Element::Live(LiveVariant::Transformed(_))))
    {
        at.pop();
    }
    at
}

/// The zoom a handle square is divided by: `zoom` itself when it is a view
/// (positive and finite), else 1.
pub fn handle_zoom(zoom: f64) -> f64 {
    if zoom > 0.0 && zoom.is_finite() {
        zoom
    } else {
        1.0
    }
}

/// Combined transform SCALE of the element at `path` — the geometric mean of
/// the linear part, `sqrt(|det|)`, multiplied over the element's own transform
/// and every ancestor (layer/group) transform. `det = a*d - b*c`.
///
/// The selection OUTLINE trace is drawn UNDER the element transform; dividing
/// its fixed pen width by this factor cancels the element transform's scaling,
/// so it renders at a constant size (still scaled by zoom, like the handle
/// squares). Returns `1.0` when there is no transform.
///
/// `det` is multiplicative, so the chain order does not matter — we just
/// multiply `sqrt(|det|)` of each non-identity transform on the path. Exact for
/// uniform scale, geometric-mean (acceptable) under non-uniform/shear. Mirrors
/// the Python reference `selection_outline_scale`.
pub fn selection_outline_scale(doc: &Document, path: &[usize]) -> f64 {
    if path.is_empty() {
        return 1.0;
    }
    let mut node = match doc.layers.get(path[0]) {
        Some(n) => n,
        None => return 1.0,
    };
    // Collect the element's own transform plus every ancestor (layer/group)
    // transform on the path, mirroring the Python walk.
    let mut transforms: Vec<Option<Transform>> = Vec::new();
    if path.len() > 1 {
        transforms.push(node.transform().copied()); // layer
        for &idx in &path[1..path.len() - 1] {
            node = match node.path_children().and_then(|c| c.get(idx)) {
                Some(n) => n,
                None => return 1.0,
            };
            transforms.push(node.child_frame_transform());
        }
        node = match node.path_children().and_then(|c| c.get(path[path.len() - 1])) {
            Some(n) => n,
            None => return 1.0,
        };
    }
    transforms.push(node.transform().copied()); // the element itself
    let mut scale = 1.0_f64;
    for t in transforms.into_iter().flatten() {
        let det = (t.a * t.d - t.b * t.c).abs();
        if det > 0.0 {
            scale *= det.sqrt();
        }
    }
    scale
}

/// The selection outline's counter-scale AT A VIEW ZOOM: the element chain's
/// [`selection_outline_scale`] times [`handle_zoom`]. A 1 px pen divided by
/// this is 1 SCREEN px at every zoom, drawn under the element transform and the
/// view transform. Finding 9's scope, ruled 2026-10-31 (the outline is chrome,
/// like the squares): before it the pen was divided by the element scale only,
/// so the edge band grew with the zoom.
pub fn selection_outline_scale_at_zoom(doc: &Document, path: &[usize], zoom: f64) -> f64 {
    selection_outline_scale(doc, path) * handle_zoom(zoom)
}
