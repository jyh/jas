//! Geometry for the live transform operation (council 2026-10-16, ruling 4).
//!
//! Pure helpers shared by the renderer (`painter::element_render`'s
//! `MappedGeometry`, the Scale Strokes OFF drawing) and by Release Transform
//! (`TransformedElem::released`), so the two cannot disagree about what a
//! mapped arc or a mapped ellipse is.

use std::rc::Rc;

use super::element::{BlendMode, CommonProps, Element, GroupElem, PathCommand, PathElem, Stroke, StrokeWidthPoint, Transform};
use super::live::{LiveElement, LiveVariant, TransformedElem};

/// The axes of an ellipse's image under the linear part of `m`.
///
/// The ellipse is `A·(cos t, sin t)` with `A = L·R(rotation)·diag(rx, ry)`. A
/// mirroring `L` (det < 0) is first made rotation-only by
/// `A·(cos t, sin t) = (A·F)·(cos −t, sin −t)` with `F = diag(1, −1)`, which
/// negates the angles and flips the sweep. Then `A = R(φ)·diag(s1, s2)·R(θ)`
/// (the closed-form 2×2 SVD), so the image has radii `s1 ≥ s2`, rotation `φ`,
/// and a point at angle `t` lands at angle `t + θ` (after the negation, when
/// mirrored). Returns `(s1, s2, φ, θ, mirrored)`. JasSwift's
/// `ellipseAxesThrough` is the same derivation.
pub fn ellipse_axes_through(m: &Transform, rx: f64, ry: f64, rotation: f64) -> (f64, f64, f64, f64, bool) {
    let (cr, sr) = (rotation.cos(), rotation.sin());
    // A = L · R(rot) · diag(rx, ry), as [[a, b], [c, d]] (row-major).
    let (a, mut b, c, mut d) = (
        (m.a * cr + m.c * sr) * rx,
        (-m.a * sr + m.c * cr) * ry,
        (m.b * cr + m.d * sr) * rx,
        (-m.b * sr + m.d * cr) * ry,
    );
    let mirrored = a * d - b * c < 0.0;
    if mirrored {
        // A·F negates A's second column.
        b = -b;
        d = -d;
    }
    let (e, f, g, h) = ((a + d) / 2.0, (a - d) / 2.0, (c + b) / 2.0, (c - b) / 2.0);
    let (q, r) = ((e * e + h * h).sqrt(), (f * f + g * g).sqrt());
    let (a1, a2) = (g.atan2(f), h.atan2(e));
    (q + r, (q - r).max(0.0), (a2 + a1) / 2.0, (a2 - a1) / 2.0, mirrored)
}

/// `elem`, newly drawn (its coordinates are the page's, and it has no
/// transform of its own that matters yet), as it must be written into a
/// container whose frame is `frame`, so that it is seen where it was drawn
/// (TOOLS_DRAWING.md, "The element lies under the pointer"). Lines, paths and
/// polygons take the container's coordinates. A rectangle, an ellipse and a
/// text do so in a frame that only moves and enlarges; in one that turns,
/// shears or mirrors their numbers cannot say where they lie, and they take
/// the transform that undoes it, in the frame's scale, so that a stroke or a
/// letter is as large as in any element beside it. A frame with no inverse
/// draws nothing, and leaves the element as it is.
pub fn drawn_into(elem: Element, frame: &Transform) -> Element {
    let Some(inv) = frame.inverse() else { return elem };
    let upright = inv.b == 0.0 && inv.c == 0.0 && inv.a > 0.0 && inv.d > 0.0;
    match elem {
        Element::Line(mut e) => {
            (e.x1, e.y1) = inv.apply_point(e.x1, e.y1);
            (e.x2, e.y2) = inv.apply_point(e.x2, e.y2);
            Element::Line(e)
        }
        Element::Polyline(mut e) => {
            for p in &mut e.points { *p = inv.apply_point(p.0, p.1); }
            Element::Polyline(e)
        }
        Element::Polygon(mut e) => {
            for p in &mut e.points { *p = inv.apply_point(p.0, p.1); }
            Element::Polygon(e)
        }
        Element::Path(mut e) => {
            e.d = map_path_commands(&e.d, &inv);
            Element::Path(e)
        }
        Element::TextPath(mut e) => {
            e.d = map_path_commands(&e.d, &inv);
            Element::TextPath(e)
        }
        other if upright => scaled_and_moved(other, &inv),
        other => {
            let k = (inv.a * inv.d - inv.b * inv.c).abs().sqrt();
            let mut e = scaled_and_moved(other, &Transform::scale(k, k));
            let back = inv.multiply(&Transform::scale(1.0 / k, 1.0 / k));
            let own = e.common().transform;
            e.common_mut().transform = Some(own.map_or(back, |o| back.multiply(&o)));
            e
        }
    }
}

/// A rectangle, an ellipse or a text through `m`, which only moves and
/// enlarges. Any other kind takes `m` as its transform.
fn scaled_and_moved(elem: Element, m: &Transform) -> Element {
    match elem {
        Element::Rect(mut e) => {
            (e.x, e.y) = m.apply_point(e.x, e.y);
            (e.width, e.height, e.rx, e.ry) = (e.width * m.a, e.height * m.d, e.rx * m.a, e.ry * m.d);
            Element::Rect(e)
        }
        Element::Ellipse(mut e) => {
            (e.cx, e.cy) = m.apply_point(e.cx, e.cy);
            (e.rx, e.ry) = (e.rx * m.a, e.ry * m.d);
            Element::Ellipse(e)
        }
        Element::Text(mut e) => {
            (e.x, e.y) = m.apply_point(e.x, e.y);
            (e.width, e.height) = (e.width * m.a, e.height * m.d);
            Element::Text(e)
        }
        mut other => {
            let own = other.common().transform;
            other.common_mut().transform = Some(own.map_or(*m, |o| m.multiply(&o)));
            other
        }
    }
}

/// Every coordinate of `path` mapped through `m`. Exact for every command: an
/// affine map preserves the reflections smooth segments imply, and an
/// elliptical arc's image is an elliptical arc (new axes from
/// [`ellipse_axes_through`], the same large-arc choice, the sweep flipped by
/// a mirror).
pub fn map_path_commands(path: &[PathCommand], m: &Transform) -> Vec<PathCommand> {
    let pt = |x: f64, y: f64| m.apply_point(x, y);
    path.iter()
        .map(|c| match *c {
            PathCommand::MoveTo { x, y } => {
                let (x, y) = pt(x, y);
                PathCommand::MoveTo { x, y }
            }
            PathCommand::LineTo { x, y } => {
                let (x, y) = pt(x, y);
                PathCommand::LineTo { x, y }
            }
            PathCommand::CurveTo { x1, y1, x2, y2, x, y } => {
                let ((x1, y1), (x2, y2), (x, y)) = (pt(x1, y1), pt(x2, y2), pt(x, y));
                PathCommand::CurveTo { x1, y1, x2, y2, x, y }
            }
            PathCommand::QuadTo { x1, y1, x, y } => {
                let ((x1, y1), (x, y)) = (pt(x1, y1), pt(x, y));
                PathCommand::QuadTo { x1, y1, x, y }
            }
            PathCommand::SmoothCurveTo { x2, y2, x, y } => {
                let ((x2, y2), (x, y)) = (pt(x2, y2), pt(x, y));
                PathCommand::SmoothCurveTo { x2, y2, x, y }
            }
            PathCommand::SmoothQuadTo { x, y } => {
                let (x, y) = pt(x, y);
                PathCommand::SmoothQuadTo { x, y }
            }
            PathCommand::ArcTo { rx, ry, x_rotation, large_arc, sweep, x, y } => {
                let (rx, ry, rot, _, mirrored) = ellipse_axes_through(m, rx, ry, x_rotation.to_radians());
                let (x, y) = pt(x, y);
                PathCommand::ArcTo { rx, ry, x_rotation: rot.to_degrees(), large_arc, sweep: sweep != mirrored, x, y }
            }
            PathCommand::ClosePath => PathCommand::ClosePath,
        })
        .collect()
}

/// √|det| of a transform: the uniform stroke scale it applies.
pub fn uniform_scale(t: &Transform) -> f64 {
    (t.a * t.d - t.b * t.c).abs().sqrt()
}

fn scaled_stroke(s: &Option<Stroke>, k: f64) -> Option<Stroke> {
    let mut s = (*s)?;
    if k != 1.0 {
        s.width *= k;
        for d in s.dash_pattern.iter_mut() {
            *d *= k;
        }
        s.dash_offset *= k;
    }
    Some(s)
}

/// `elem` with `m` BAKED INTO ITS COORDINATES and its stroke left at the
/// authored width: the Scale Strokes OFF drawing as a static element (Release
/// Transform, OFF). The picture is unchanged, and the element keeps its kind
/// wherever its kind can hold the result:
///
/// * a rect under an AXIS-ALIGNED matrix stays a rect (its corner radii scale
///   per axis); under a rotation or shear it becomes a path (a parallelogram is
///   not a rect);
/// * an ellipse stays an ellipse under ANY matrix: its image's axes come from
///   [`ellipse_axes_through`], and a rotation (which scales no stroke) goes on
///   its transform;
/// * lines, polylines, polygons and paths map their points;
/// * a group maps its children, and a compound shape its operands;
/// * text keeps its glyphs and takes the matrix on its transform;
/// * a live copy, a recorded and a generated shape have no coordinates of their
///   own, so the matrix stays a live one round them ([`kept`]).
///
/// The element's OWN transform is folded into the mapping first, and it scales
/// the stroke by its √|det| (`k`), exactly as the renderer's `MappedGeometry`
/// does: exact when that transform is uniform, the stated limit when not. A
/// brush is not scaled by `k`: its size is its library's.
pub fn map_element_geometry(elem: &Element, m: &Transform) -> Element {
    map_with(elem, m, 1.0)
}

fn scaled_widths(points: &[StrokeWidthPoint], k: f64) -> Vec<StrokeWidthPoint> {
    points.iter().map(|p| StrokeWidthPoint { width_left: p.width_left * k, width_right: p.width_right * k, ..*p }).collect()
}

/// `child` under `m`, its stroke scaled by `k` and not by `m`: a live operation
/// of its own, for a child whose coordinates cannot hold it. `k` goes onto the
/// child as a plain scale, which scales a stroke, and comes out of the matrix.
fn kept(child: &Element, m: &Transform, k: f64) -> TransformedElem {
    if k == 1.0 || k == 0.0 {
        return TransformedElem::new(Rc::new(child.clone()), *m, false);
    }
    let mut child = child.clone();
    place_under(child.common_mut(), &Transform::scale(k, k));
    TransformedElem::new(Rc::new(child), m.multiply(&Transform::scale(1.0 / k, 1.0 / k)), false)
}

/// Whether an operation that keeps strokes stays a live one round `child`,
/// whatever is done to end it: nothing else can hold what it does.
pub fn keeps_its_operation(child: &Element) -> bool {
    matches!(child, Element::Live(LiveVariant::Reference(_) | LiveVariant::Recorded(_) | LiveVariant::Generated(_)))
}

/// `elem` in the place of a wrapper that wore `worn`, looking as it did. It
/// wears that itself, or, where it cannot, a group round it does (the rule of
/// [`crate::geometry::live::ReferenceElem::detached`]). If `elem` has no id of
/// its own, the wrapper's id is handed back to the released element (or its
/// wrapping group) so live copies keep their target; the wrapper's name and
/// lock end with it.
pub fn wearing(worn: &CommonProps, mut elem: Element) -> Element {
    let own = elem.common_mut();
    let blends = own.mode != BlendMode::Normal;
    let handed_id = if own.id.is_none() { worn.id.clone() } else { None };
    if worn.mask.is_some() || blends && (worn.opacity < 1.0 || worn.mode != BlendMode::Normal) {
        let common = CommonProps { id: handed_id, name: None, locked: false, ..worn.clone() };
        return Element::Group(GroupElem { children: vec![Rc::new(elem)], common, isolated_blending: false, knockout_group: false });
    }
    if !blends { own.mode = worn.mode; }
    own.opacity *= worn.opacity;
    own.visibility = own.visibility.min(worn.visibility);
    if let Some(id) = handed_id {
        own.id = Some(id);
    }
    if let Some(over) = worn.transform {
        place_under(own, &over);
    }
    elem
}

/// What an operation that keeps strokes draws: `paint` is given its child with
/// the matrix in the coordinates, standing where the operation did. A live
/// copy's original is mapped in the copy's place, and a shape that is its own
/// outline is that outline.
pub fn draw_kept(t: &TransformedElem, paint: impl FnOnce(&Element)) {
    match &*t.child {
        Element::Live(LiveVariant::Reference(copy)) => crate::document::id_index::draw_original(copy, |original| {
            let there = GroupElem { children: vec![Rc::new(original.clone())], common: copy.common.clone(), isolated_blending: false, knockout_group: false };
            paint(&map_with(&Element::Group(there), &t.matrix, 1.0));
        }),
        Element::Live(v @ (LiveVariant::Recorded(_) | LiveVariant::Generated(_))) => {
            let (rings, fill, stroke) = crate::painter::element_render::live_paint(v);
            paint(&map_with(&Element::Path(PathElem {
                d: crate::painter::element_render::live_rings_path(&rings),
                fill, stroke,
                width_points: Vec::new(),
                common: v.common().clone(),
                fill_gradient: None,
                stroke_gradient: None,
                fill_rule: crate::algorithms::boolean::RESULT_FILL_RULE.into(),
                stroke_brush: None,
                stroke_brush_overrides: None,
            }), &t.matrix, 1.0));
        }
        child => paint(&map_with(child, &t.matrix, 1.0)),
    }
}

/// Like [`draw_kept`], but resolves live copies, recorded, and generated
/// children under the caller's `resolver` (rather than the thread-local
/// document registry) and passes both the mapped element and its resolver to
/// `f`. Mirrors Swift `drawnKept`.
pub fn drawn_kept_with<R>(
    t: &TransformedElem,
    precision: f64,
    resolver: &dyn crate::geometry::live::ElementResolver,
    f: impl FnOnce(&Element, &dyn crate::geometry::live::ElementResolver) -> R,
) -> Option<R> {
    use crate::geometry::live::{VisitSet, Within};
    match &*t.child {
        Element::Live(LiveVariant::Reference(copy)) => {
            let original = copy.drawn(resolver)?;
            let there = Element::Group(GroupElem {
                children: vec![original],
                common: copy.common.clone(),
                isolated_blending: false,
                knockout_group: false,
            });
            let mapped = map_with(&there, &t.matrix, 1.0);
            Some(f(&mapped, &Within { outside: resolver, original: &copy.target }))
        }
        Element::Live(LiveVariant::Recorded(r)) => {
            let rings = r.evaluate_with(precision, resolver, &mut VisitSet::new());
            let shape = Element::Path(PathElem {
                d: crate::painter::element_render::live_rings_path(&rings),
                fill: r.fill,
                stroke: r.stroke,
                width_points: Vec::new(),
                common: r.common.clone(),
                fill_gradient: None,
                stroke_gradient: None,
                fill_rule: crate::algorithms::boolean::RESULT_FILL_RULE.into(),
                stroke_brush: None,
                stroke_brush_overrides: None,
            });
            let mapped = map_with(&shape, &t.matrix, 1.0);
            Some(f(&mapped, resolver))
        }
        Element::Live(LiveVariant::Generated(g)) => {
            let rings = g.evaluate_with(precision, resolver, &mut VisitSet::new());
            let shape = Element::Path(PathElem {
                d: crate::painter::element_render::live_rings_path(&rings),
                fill: g.fill,
                stroke: g.stroke,
                width_points: Vec::new(),
                common: g.common.clone(),
                fill_gradient: None,
                stroke_gradient: None,
                fill_rule: crate::algorithms::boolean::RESULT_FILL_RULE.into(),
                stroke_brush: None,
                stroke_brush_overrides: None,
            });
            let mapped = map_with(&shape, &t.matrix, 1.0);
            Some(f(&mapped, resolver))
        }
        child => {
            let mapped = map_with(child, &t.matrix, 1.0);
            Some(f(&mapped, resolver))
        }
    }
}

/// `elem` under `m_in`, its stroke scaled by `k_in`, and its mask with it: the
/// artwork is mapped as the shape is, whether it follows the shape's transform
/// or stands where it was unlinked. What is left on the transform (a text's
/// matrix, an ellipse's turn) a linked mask still follows.
fn map_with(elem: &Element, m_in: &Transform, k_in: f64) -> Element {
    let mut out = map_shape(elem, m_in, k_in);
    let Some(mask) = elem.common().mask.as_deref().filter(|_| !keeps_its_operation(elem)) else { return out };
    let stands = if mask.linked { elem.transform().copied() } else { mask.unlink_transform };
    let (mut m, k) = stands.map_or((*m_in, k_in), |t| (m_in.multiply(&t), k_in * uniform_scale(&t)));
    let common = out.common_mut();
    if mask.linked && common.transform == Some(m) { return out }
    if let Some(back) = common.transform.filter(|_| mask.linked).and_then(|t| t.inverse()) {
        m = back.multiply(&m);
    }
    let mut mapped = mask.clone();
    (mapped.subtree, mapped.unlink_transform) = (Box::new(map_with(&mask.subtree, &m, k)), None);
    common.mask = Some(Box::new(mapped));
    out
}

/// `common`, standing under `over` from here on, and its mask with it.
pub fn place_under(common: &mut CommonProps, over: &Transform) {
    let under = |t: Option<Transform>| Some(t.map_or(*over, |own| over.multiply(&own)));
    common.transform = under(common.transform);
    if let Some(mask) = common.mask.as_mut().filter(|m| !m.linked) {
        mask.unlink_transform = under(mask.unlink_transform);
    }
}

fn map_shape(elem: &Element, m_in: &Transform, k_in: f64) -> Element {
    let (m, k) = match elem.transform() {
        Some(t) => (m_in.multiply(t), k_in * uniform_scale(t)),
        None => (*m_in, k_in),
    };
    let axis_aligned = m.b == 0.0 && m.c == 0.0;
    match elem {
        Element::Rect(e) if axis_aligned => {
            let (x0, y0) = m.apply_point(e.x, e.y);
            let (x1, y1) = m.apply_point(e.x + e.width, e.y + e.height);
            let mut r = e.clone();
            (r.x, r.y, r.width, r.height) = (x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs());
            (r.rx, r.ry) = (e.rx * m.a.abs(), e.ry * m.d.abs());
            r.stroke = scaled_stroke(&e.stroke, k);
            r.common.transform = None;
            Element::Rect(r)
        }
        Element::Rect(e) => {
            let d = crate::painter::element_render::rect_geometry_path(e);
            Element::Path(PathElem {
                d: map_path_commands(&d, &m),
                fill: e.fill,
                stroke: scaled_stroke(&e.stroke, k),
                width_points: Vec::new(),
                common: super::element::CommonProps { transform: None, ..e.common.clone() },
                fill_gradient: e.fill_gradient.clone(),
                stroke_gradient: e.stroke_gradient.clone(),
                fill_rule: Default::default(),
                stroke_brush: None,
                stroke_brush_overrides: None,
            })
        }
        Element::Ellipse(e) => {
            let (rx, ry, rot, _, _) = ellipse_axes_through(&m, e.rx, e.ry, 0.0);
            let (cx, cy) = m.apply_point(e.cx, e.cy);
            let mut out = e.clone();
            (out.cx, out.cy, out.rx, out.ry) = (cx, cy, rx, ry);
            out.stroke = scaled_stroke(&e.stroke, k);
            out.common.transform = if rot == 0.0 {
                None
            } else {
                Some(Transform::rotate(rot.to_degrees()).around_point(cx, cy))
            };
            Element::Ellipse(out)
        }
        Element::Line(e) => {
            let mut out = e.clone();
            ((out.x1, out.y1), (out.x2, out.y2)) = (m.apply_point(e.x1, e.y1), m.apply_point(e.x2, e.y2));
            out.stroke = scaled_stroke(&e.stroke, k);
            out.width_points = scaled_widths(&e.width_points, k);
            out.common.transform = None;
            Element::Line(out)
        }
        Element::Polyline(e) => {
            let mut out = e.clone();
            out.points = e.points.iter().map(|&(x, y)| m.apply_point(x, y)).collect();
            out.stroke = scaled_stroke(&e.stroke, k);
            out.common.transform = None;
            Element::Polyline(out)
        }
        Element::Polygon(e) => {
            let mut out = e.clone();
            out.points = e.points.iter().map(|&(x, y)| m.apply_point(x, y)).collect();
            out.stroke = scaled_stroke(&e.stroke, k);
            out.common.transform = None;
            Element::Polygon(out)
        }
        Element::Path(e) => {
            let mut out = e.clone();
            out.d = map_path_commands(&e.d, &m);
            out.stroke = scaled_stroke(&e.stroke, k);
            out.width_points = scaled_widths(&e.width_points, k);
            out.common.transform = None;
            Element::Path(out)
        }
        Element::Group(g) => {
            let mut out = g.clone();
            out.children = g.children.iter().map(|c| Rc::new(map_with(c, &m, k))).collect();
            out.common.transform = None;
            Element::Group(out)
        }
        Element::Layer(l) => {
            let mut out = l.clone();
            out.children = l.children.iter().map(|c| Rc::new(map_with(c, &m, k))).collect();
            out.common.transform = None;
            Element::Layer(out)
        }
        // A wrapper inside: an OFF one composes into one OFF wrapper (exact);
        // an ON one scales what it holds by its √|det|, the renderer's rule.
        Element::Live(LiveVariant::Transformed(t)) => {
            let worn = CommonProps { transform: None, ..t.common.clone() };
            if t.scale_strokes {
                let mut out = wearing(&worn, map_with(&t.child, &m.multiply(&t.matrix), k * uniform_scale(&t.matrix)));
                if t.common.locked {
                    out.common_mut().locked = true;
                }
                out
            } else {
                Element::Live(LiveVariant::Transformed(TransformedElem { common: worn, ..kept(&t.child, &m.multiply(&t.matrix), k) }))
            }
        }
        // The stroke goes round what the operands make, so they carry the map.
        Element::Live(LiveVariant::CompoundShape(cs)) => {
            let mut out = cs.clone();
            out.operands = cs.operands.iter().map(|c| Rc::new(map_with(c, &m, k))).collect();
            out.stroke = scaled_stroke(&cs.stroke, k);
            out.common.transform = None;
            Element::Live(LiveVariant::CompoundShape(out))
        }
        _ if keeps_its_operation(elem) => Element::Live(LiveVariant::Transformed(kept(elem, m_in, k_in))),
        // Text keeps its glyphs and takes the matrix on its transform; divide
        // any stroke by the matrix's uniform scale so the rendered width stays
        // `k` times the authored width (Scale Strokes OFF).
        Element::Text(e) => {
            let mut out = e.clone();
            let u = uniform_scale(&m);
            if u > 0.0 {
                out.stroke = scaled_stroke(&e.stroke, k / u);
            }
            out.common.transform = Some(m);
            Element::Text(out)
        }
        Element::TextPath(e) => {
            let mut out = e.clone();
            let u = uniform_scale(&m);
            if u > 0.0 {
                out.stroke = scaled_stroke(&e.stroke, k / u);
            }
            out.common.transform = Some(m);
            Element::TextPath(out)
        }
        _ => {
            let mut out = elem.clone();
            out.common_mut().transform = Some(m);
            out
        }
    }
}
