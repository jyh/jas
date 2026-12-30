//! The hit test's law: a click hits what is painted, not a bounding box.
//!
//! The statement is `transcripts/SELECTION_TOOL.md` § Hit test: painted
//! geometry; the executable meaning is the reference's
//! `workspace_interpreter/hit_law.py`, which this module mirrors function
//! for function (as does JasSwift `HitLaw.swift`). `doc_primitives::hit_test`
//! and `hit_test_deep` walk the document and ask [`painted_hit`] /
//! [`deep_hit`] about each element.

use std::f64::consts::PI;

use crate::geometry::element::{is_closed_shape, Element, FillRule, PathCommand, StrokeAlign, Transform, Visibility};
use crate::geometry::live::{resolved_rings, ElementResolver, LiveVariant, Within};

/// How far from a painted edge a click still hits, in pixels of the screen.
pub(crate) const HIT_TOLERANCE: f64 = 3.0;

/// [`HIT_TOLERANCE`] in document units, for the view the document is
/// registered with (`doc_primitives::register_document_at`).
fn tolerance() -> f64 {
    HIT_TOLERANCE / super::doc_primitives::current_zoom()
}

/// Line segments per Bezier segment; the path flattener's own count.
const CURVE_STEPS: usize = 20;

/// Sides of the polygon that stands in for an ellipse outline.
const ELLIPSE_SIDES: usize = 64;

/// One flattened subpath: its points and whether it is closed.
type Polyline = (Vec<(f64, f64)>, bool);

// ── Geometry helpers ─────────────────────────────────────

fn dist_to_segment(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    if len2 == 0.0 {
        return (px - ax).hypot(py - ay);
    }
    let t = (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0);
    (px - (ax + t * dx)).hypot(py - (ay + t * dy))
}

/// Distance to the nearest segment of any polyline.
fn dist_to_outline(px: f64, py: f64, polylines: &[Polyline]) -> f64 {
    let mut best = f64::INFINITY;
    for (pts, closed) in polylines {
        let n = pts.len();
        if n == 1 {
            best = best.min((px - pts[0].0).hypot(py - pts[0].1));
            continue;
        }
        let last = if *closed { n } else { n.saturating_sub(1) };
        for i in 0..last {
            let (ax, ay) = pts[i];
            let (bx, by) = pts[(i + 1) % n];
            best = best.min(dist_to_segment(px, py, ax, ay, bx, by));
        }
    }
    best
}

/// Compose an outer local-to-document transform with an optional inner one.
pub(crate) fn compose_to_doc(to_doc: Option<&Transform>, own: Option<&Transform>) -> Option<Transform> {
    match (to_doc, own) {
        (None, None) => None,
        (Some(outer), None) => Some(outer.clone()),
        (None, Some(inner)) => Some(inner.clone()),
        (Some(outer), Some(inner)) => Some(outer.multiply(inner)),
    }
}

/// Exact Euclidean distance from `(vx, vy)`, a point outside it, to the ellipse
/// `M * disk(r)`, where `M = [[a, c], [b, d]]` has an inverse.
fn dist_to_ellipse(vx: f64, vy: f64, a: f64, b: f64, c: f64, d: f64, r: f64) -> f64 {
    let s11 = a * a + c * c;
    let s12 = a * b + c * d;
    let s22 = b * b + d * d;
    let tr = s11 + s22;
    let diff = s11 - s22;
    let h = diff.hypot(2.0 * s12);
    let l1 = 0.5 * (tr + h);
    let l2 = (0.5 * (tr - h)).max(0.0);
    let e0 = r * l1.sqrt();
    let e1 = r * l2.sqrt();
    if e0 - e1 <= 1e-12 * e0 {
        return (vx.hypot(vy) - e0).max(0.0);
    }
    let (mut qx, mut qy) = if s11 >= s22 {
        (0.5 * (h + diff), s12)
    } else {
        (s12, 0.5 * (h - diff))
    };
    let qlen = qx.hypot(qy);
    qx /= qlen;
    qy /= qlen;
    let y0 = (vx * qx + vy * qy).abs();
    let y1 = (-vx * qy + vy * qx).abs();
    if e1 <= 1e-12 * e0 {
        return (y0 - e0).max(0.0).hypot(y1);
    }
    let z0 = y0 / e0;
    let z1 = y1 / e1;
    let ratio = (e0 / e1).powi(2);
    let mut lo = 0.0;
    let mut hi = (ratio * z0).hypot(z1) - 1.0;
    for _ in 0..54 {
        let mid = 0.5 * (lo + hi);
        let t0 = (ratio * z0) / (mid + ratio);
        let t1 = z1 / (mid + 1.0);
        if t0 * t0 + t1 * t1 > 1.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let s = 0.5 * (lo + hi);
    let x0 = (ratio * y0) / (s + ratio);
    let x1 = y1 / (s + 1.0);
    (x0 - y0).hypot(x1 - y1)
}

/// Document-space distance from `(dx, dy) = t(lx, ly)` to `t(capsule([A, B], r))`.
#[allow(clippy::too_many_arguments)]
fn dist_to_transformed_segment(
    dx: f64, dy: f64, lx: f64, ly: f64,
    ax: f64, ay: f64, bx: f64, by: f64,
    t: &Transform, r: f64,
) -> f64 {
    let (pax, pay) = t.apply_point(ax, ay);
    let (pbx, pby) = t.apply_point(bx, by);
    if dist_to_segment(lx, ly, ax, ay, bx, by) <= r {
        return 0.0;
    }
    let (ux, uy) = (pbx - pax, pby - pay);
    let seg_len = ux.hypot(uy);
    if seg_len <= 1e-15 {
        return dist_to_ellipse(dx - pax, dy - pay, t.a, t.b, t.c, t.d, r);
    }
    let (ex, ey) = (ux / seg_len, uy / seg_len);
    let (mut nx, mut ny) = (-ey, ex);
    let (vx, vy) = (dx - pax, dy - pay);
    if vx * nx + vy * ny < 0.0 {
        nx = -nx;
        ny = -ny;
    }
    let gx = t.a * nx + t.b * ny;
    let gy = t.c * nx + t.d * ny;
    let glen = gx.hypot(gy);
    let w_perp = r * glen;
    let v_n = vx * nx + vy * ny;
    if v_n >= w_perp {
        let ux_loc = r * gx / glen;
        let uy_loc = r * gy / glen;
        let del_x = t.a * ux_loc + t.c * uy_loc;
        let del_y = t.b * ux_loc + t.d * uy_loc;
        let s_par = (vx - del_x) * ex + (vy - del_y) * ey;
        if (0.0..=seg_len).contains(&s_par) {
            return v_n - w_perp;
        }
    }
    dist_to_ellipse(dx - pax, dy - pay, t.a, t.b, t.c, t.d, r)
        .min(dist_to_ellipse(dx - pbx, dy - pby, t.a, t.b, t.c, t.d, r))
}

/// Document-space distance from `(dx, dy)` to `t(polylines)` expanded in local
/// coordinates by stroke reach `r`; infinite where it is more than
/// [`tolerance`] by the bare line and the widest that `t` makes the stroke
/// (an ellipse is asked by bisection, too dear for every segment of a drawing).
fn dist_to_transformed_outline(
    dx: f64, dy: f64, lx: f64, ly: f64,
    polylines: &[Polyline], t: &Transform, r: f64,
) -> f64 {
    let widest = r * (t.a * t.a + t.b * t.b + t.c * t.c + t.d * t.d).sqrt();
    let mut best = f64::INFINITY;
    for (pts, closed) in polylines {
        let n = pts.len();
        // A single point is a segment from it to itself.
        let last = if *closed || n == 1 { n } else { n.saturating_sub(1) };
        for i in 0..last {
            let (ax, ay) = pts[i];
            let (bx, by) = pts[(i + 1) % n];
            let ((pax, pay), (pbx, pby)) = (t.apply_point(ax, ay), t.apply_point(bx, by));
            if dist_to_segment(dx, dy, pax, pay, pbx, pby) > widest + tolerance() {
                continue;
            }
            best = best.min(dist_to_transformed_segment(dx, dy, lx, ly, ax, ay, bx, by, t, r));
            if best == 0.0 {
                return 0.0;
            }
        }
    }
    best
}

/// Winding number of `ring` (implicitly closed) around the point.
fn winding(px: f64, py: f64, ring: &[(f64, f64)]) -> i32 {
    let mut w = 0;
    let n = ring.len();
    for i in 0..n {
        let (ax, ay) = ring[i];
        let (bx, by) = ring[(i + 1) % n];
        let cross = (bx - ax) * (py - ay) - (px - ax) * (by - ay);
        if ay <= py {
            if by > py && cross > 0.0 {
                w += 1;
            }
        } else if by <= py && cross < 0.0 {
            w -= 1;
        }
    }
    w
}

fn inside_rings(px: f64, py: f64, outline: &[Polyline], even_odd: bool) -> bool {
    let total: i32 = outline
        .iter()
        .filter(|(pts, _)| pts.len() >= 3)
        .map(|(pts, _)| winding(px, py, pts))
        .sum();
    if even_odd {
        total % 2 != 0
    } else {
        total != 0
    }
}

fn ellipse_polygon(cx: f64, cy: f64, rx: f64, ry: f64) -> Vec<(f64, f64)> {
    (0..ELLIPSE_SIDES)
        .map(|k| {
            let a = 2.0 * PI * k as f64 / ELLIPSE_SIDES as f64;
            (cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

/// Flatten path commands to one polyline per subpath. Unlike
/// `flatten_path_commands`, a MoveTo starts a NEW polyline, so nothing is
/// drawn between one subpath's end and the next one's start. Smooth curves
/// and arcs go straight to their end point, as in the path flattener.
pub fn path_subpaths(d: &[PathCommand]) -> Vec<Polyline> {
    let mut out: Vec<Polyline> = Vec::new();
    let mut cur: Vec<(f64, f64)> = Vec::new();
    let (mut cx, mut cy, mut sx, mut sy) = (0.0, 0.0, 0.0, 0.0);
    for cmd in d {
        match *cmd {
            PathCommand::MoveTo { x, y } => {
                if !cur.is_empty() {
                    out.push((std::mem::take(&mut cur), false));
                }
                cur.push((x, y));
                (cx, cy, sx, sy) = (x, y, x, y);
            }
            PathCommand::ClosePath => {
                if !cur.is_empty() {
                    out.push((std::mem::take(&mut cur), true));
                }
                (cx, cy) = (sx, sy);
            }
            _ => {
                if cur.is_empty() {
                    cur.push((cx, cy));
                }
                let (x, y) = match *cmd {
                    PathCommand::CurveTo { x1, y1, x2, y2, x, y } => {
                        for i in 1..=CURVE_STEPS {
                            let t = i as f64 / CURVE_STEPS as f64;
                            let mt = 1.0 - t;
                            cur.push((
                                mt.powi(3) * cx + 3.0 * mt.powi(2) * t * x1
                                    + 3.0 * mt * t.powi(2) * x2 + t.powi(3) * x,
                                mt.powi(3) * cy + 3.0 * mt.powi(2) * t * y1
                                    + 3.0 * mt * t.powi(2) * y2 + t.powi(3) * y,
                            ));
                        }
                        (x, y)
                    }
                    PathCommand::QuadTo { x1, y1, x, y } => {
                        for i in 1..=CURVE_STEPS {
                            let t = i as f64 / CURVE_STEPS as f64;
                            let mt = 1.0 - t;
                            cur.push((
                                mt.powi(2) * cx + 2.0 * mt * t * x1 + t.powi(2) * x,
                                mt.powi(2) * cy + 2.0 * mt * t * y1 + t.powi(2) * y,
                            ));
                        }
                        (x, y)
                    }
                    PathCommand::LineTo { x, y }
                    | PathCommand::SmoothCurveTo { x, y, .. }
                    | PathCommand::SmoothQuadTo { x, y }
                    | PathCommand::ArcTo { x, y, .. } => {
                        cur.push((x, y));
                        (x, y)
                    }
                    PathCommand::MoveTo { .. } | PathCommand::ClosePath => unreachable!(),
                };
                (cx, cy) = (x, y);
            }
        }
    }
    if !cur.is_empty() {
        out.push((cur, false));
    }
    out
}

// ── The law ──────────────────────────────────────────────

/// Polylines for a leaf, or `None` when the leaf is hit by its bounding
/// box instead (text).
fn outline(elem: &Element, resolver: &dyn ElementResolver) -> Option<Vec<Polyline>> {
    match elem {
        Element::Line(e) => Some(vec![(vec![(e.x1, e.y1), (e.x2, e.y2)], false)]),
        Element::Rect(e) => {
            let (x, y, w, h) = (e.x, e.y, e.width, e.height);
            Some(vec![(vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)], true)])
        }
        Element::Ellipse(e) => Some(vec![(ellipse_polygon(e.cx, e.cy, e.rx, e.ry), true)]),
        Element::Polyline(e) => Some(vec![(e.points.clone(), false)]),
        Element::Polygon(e) => Some(vec![(e.points.clone(), true)]),
        Element::Path(e) => Some(path_subpaths(&e.d)),
        Element::Live(
            LiveVariant::CompoundShape(_)
            | LiveVariant::Recorded(_)
            | LiveVariant::Generated(_),
        ) => resolved_rings(elem, resolver)
            .map(|rings| rings.into_iter().map(|ring| (ring, true)).collect()),
        _ => None,
    }
}

fn inside_fill(elem: &Element, outline: &[Polyline], px: f64, py: f64) -> bool {
    match elem {
        Element::Line(_) => false,
        Element::Rect(e) => {
            e.x <= px && px <= e.x + e.width && e.y <= py && py <= e.y + e.height
        }
        Element::Ellipse(e) => {
            if e.rx <= 0.0 || e.ry <= 0.0 {
                return false;
            }
            let (nx, ny) = ((px - e.cx) / e.rx, (py - e.cy) / e.ry);
            nx * nx + ny * ny <= 1.0
        }
        Element::Path(e) => inside_rings(px, py, outline, e.fill_rule == FillRule::EvenOdd),
        Element::Live(_) => inside_rings(px, py, outline, true),
        _ => inside_rings(px, py, outline, false),
    }
}

fn box_contains(elem: &Element, px: f64, py: f64) -> bool {
    let (bx, by, bw, bh) = elem.bounds();
    bx <= px && px <= bx + bw && by <= py && py <= by + bh
}

/// Map a point from the parent's coordinates into `elem`'s own; `None`
/// when the element's transform cannot be inverted.
pub fn to_local(elem: &Element, px: f64, py: f64) -> Option<(f64, f64)> {
    match elem.transform() {
        None => Some((px, py)),
        Some(t) => t.inverse().map(|inv| inv.apply_point(px, py)),
    }
}

/// Whether a non-container element is hit at (px, py), given in its
/// PARENT's coordinates, which `to_doc` maps to the document's (`None` = identity).
fn leaf_painted_hit_with(
    elem: &Element, px: f64, py: f64, outline_mode: bool,
    resolver: &dyn ElementResolver, to_doc: Option<&Transform>,
    include_locked: bool,
) -> bool {
    let (doc_x, doc_y) = match to_doc {
        None => (px, py),
        Some(t) => t.apply_point(px, py),
    };
    let Some((px, py)) = to_local(elem, px, py) else {
        return false;
    };
    let leaf_to_doc = compose_to_doc(to_doc, elem.transform());
    if let Element::Live(LiveVariant::Transformed(t)) = elem {
        let vis = if outline_mode { Visibility::Outline } else { Visibility::Preview };
        if t.scale_strokes {
            let Some(inv) = t.matrix.inverse() else {
                return false;
            };
            let (lx, ly) = inv.apply_point(px, py);
            let next_to_doc = compose_to_doc(leaf_to_doc.as_ref(), Some(&t.matrix));
            return painted_hit_in_with(
                &t.child, lx, ly, vis, resolver, next_to_doc.as_ref(), include_locked,
            );
        }
        if blocks_hit_with(&t.child, vis, include_locked).is_none() {
            return false;
        }
        return crate::geometry::transformed::drawn_kept_with(
            t,
            crate::geometry::live::DEFAULT_PRECISION,
            resolver,
            |drawn, within| {
                painted_hit_in_with(drawn, px, py, vis, within, leaf_to_doc.as_ref(), include_locked)
            },
        )
        .unwrap_or(false);
    }
    if let Element::Live(LiveVariant::Reference(r)) = elem {
        let vis = if outline_mode { Visibility::Outline } else { Visibility::Preview };
        return r.drawn(resolver).is_some_and(|original| {
            painted_hit_in_with(
                &original, px, py, vis,
                &Within { outside: resolver, original: &r.target },
                leaf_to_doc.as_ref(),
                include_locked,
            )
        });
    }
    let Some(outline) = outline(elem, resolver) else {
        return box_contains(elem, px, py);
    };
    if outline_mode {
        return match leaf_to_doc.as_ref() {
            Some(t) => dist_to_transformed_outline(doc_x, doc_y, px, py, &outline, t, 0.0) <= tolerance(),
            None => dist_to_outline(px, py, &outline) <= tolerance(),
        };
    }
    let has_fill = elem.fill().is_some() || elem.fill_gradient().is_some();
    if has_fill && inside_fill(elem, &outline, px, py) {
        return true;
    }
    if let Some(s) = elem.stroke() {
        let reach = if s.on(is_closed_shape(elem)) == StrokeAlign::Center { s.width / 2.0 } else { s.width };
        return match leaf_to_doc.as_ref() {
            Some(t) => dist_to_transformed_outline(doc_x, doc_y, px, py, &outline, t, reach) <= tolerance(),
            None => dist_to_outline(px, py, &outline) <= reach + tolerance(),
        };
    }
    false
}

/// The effective visibility of `elem` under `cap`, or `None` when the
/// element (and everything inside it) cannot be hit.
pub fn blocks_hit(elem: &Element, cap: Visibility) -> Option<Visibility> {
    blocks_hit_with(elem, cap, false)
}

fn blocks_hit_with(elem: &Element, cap: Visibility, include_locked: bool) -> Option<Visibility> {
    if !include_locked && elem.locked() {
        return None;
    }
    let vis = std::cmp::min(cap, elem.visibility());
    (vis != Visibility::Invisible).then_some(vis)
}

/// Whether `elem` is hit at (px, py), given in document coordinates,
/// under the inherited visibility `cap`. A group is hit when any child is, and
/// a live copy where what it draws is.
pub fn painted_hit(elem: &Element, px: f64, py: f64, cap: Visibility, resolver: &dyn ElementResolver) -> bool {
    painted_hit_in(elem, px, py, cap, resolver, None)
}

/// Same as [`painted_hit`], with `(px, py)` in `elem`'s parent coordinates and
/// `to_doc` mapping parent coordinates to document coordinates (`None` = identity).
pub(crate) fn painted_hit_in(
    elem: &Element, px: f64, py: f64, cap: Visibility,
    resolver: &dyn ElementResolver, to_doc: Option<&Transform>,
) -> bool {
    painted_hit_in_with(elem, px, py, cap, resolver, to_doc, false)
}

fn painted_hit_in_with(
    elem: &Element, px: f64, py: f64, cap: Visibility,
    resolver: &dyn ElementResolver, to_doc: Option<&Transform>,
    include_locked: bool,
) -> bool {
    let Some(vis) = blocks_hit_with(elem, cap, include_locked) else {
        return false;
    };
    if let (true, Some(children)) = (elem.is_group_or_layer(), elem.children()) {
        let Some((lx, ly)) = to_local(elem, px, py) else {
            return false;
        };
        let next_to_doc = compose_to_doc(to_doc, elem.transform());
        return children.iter().rev().any(|c| {
            painted_hit_in_with(c, lx, ly, vis, resolver, next_to_doc.as_ref(), include_locked)
        });
    }
    leaf_painted_hit_with(elem, px, py, vis == Visibility::Outline, resolver, to_doc, include_locked)
}

/// The deepest painted leaf under (px, py) inside `elem`, as a path.
/// Coordinates are in document space.
pub fn deep_hit(
    elem: &Element,
    path: Vec<usize>,
    px: f64,
    py: f64,
    cap: Visibility,
    resolver: &dyn ElementResolver,
) -> Option<Vec<usize>> {
    deep_hit_in(elem, path, px, py, cap, resolver, None, false)
}

/// Same as [`deep_hit`], except locked elements and containers remain hittable
/// while hidden ones stay excluded (Eyedropper source sampling, row 896).
pub fn deep_hit_including_locked(
    elem: &Element,
    path: Vec<usize>,
    px: f64,
    py: f64,
    cap: Visibility,
    resolver: &dyn ElementResolver,
) -> Option<Vec<usize>> {
    deep_hit_in(elem, path, px, py, cap, resolver, None, true)
}

fn deep_hit_in(
    elem: &Element,
    path: Vec<usize>,
    px: f64,
    py: f64,
    cap: Visibility,
    resolver: &dyn ElementResolver,
    to_doc: Option<&Transform>,
    include_locked: bool,
) -> Option<Vec<usize>> {
    let vis = blocks_hit_with(elem, cap, include_locked)?;
    if let (true, Some(children)) = (elem.is_group_or_layer(), elem.children()) {
        let (lx, ly) = to_local(elem, px, py)?;
        let next_to_doc = compose_to_doc(to_doc, elem.transform());
        for (i, child) in children.iter().enumerate().rev() {
            let mut p = path.clone();
            p.push(i);
            if let Some(r) = deep_hit_in(
                child, p, lx, ly, vis, resolver, next_to_doc.as_ref(), include_locked,
            ) {
                return Some(r);
            }
        }
        return None;
    }
    leaf_painted_hit_with(elem, px, py, vis == Visibility::Outline, resolver, to_doc, include_locked)
        .then_some(path)
}

#[cfg(test)]
mod tests {
    use crate::geometry::test_json::test_json_to_document;
    use crate::interpreter::doc_primitives::{hit_test, hit_test_deep, register_document, register_document_at};
    use crate::interpreter::expr_types::Value;

    /// Replays `test_fixtures/algorithms/painted_hit.json`, the corpus the
    /// reference writes from its hand-derived expectations
    /// (`workspace_interpreter/tests/test_hit_law.py`).
    #[test]
    fn the_shared_painted_hit_corpus() {
        let text = std::fs::read_to_string("../test_fixtures/algorithms/painted_hit.json")
            .expect("painted_hit.json");
        let corpus: serde_json::Value = serde_json::from_str(&text).unwrap();
        let cases = corpus["cases"].as_array().unwrap();
        // Anti-vacuity: the corpus is the reference's 99 rows (a floor).
        assert!(cases.len() >= 128, "corpus has {} rows", cases.len());
        let mut failures = Vec::new();
        for case in cases {
            let doc = test_json_to_document(&case["document"].to_string());
            let (x, y) = (case["x"].as_f64().unwrap(), case["y"].as_f64().unwrap());
            let got = {
                let _g = register_document_at(doc, case["zoom"].as_f64().unwrap_or(1.0));
                if case["deep"].as_bool().unwrap() { hit_test_deep(x, y) } else { hit_test(x, y) }
            };
            let expect = match case["expect"].as_array() {
                None => Value::Null,
                Some(p) => Value::Path(p.iter().map(|v| v.as_u64().unwrap() as usize).collect()),
            };
            if got != expect {
                failures.push(format!("{}: got {:?}, law says {:?}", case["name"], got, expect));
            }
        }
        assert!(failures.is_empty(), "{} of {} rows:\n{}", failures.len(), cases.len(), failures.join("\n"));
    }

    /// A compound's own fill, which the corpus cannot carry (test_json omits
    /// a compound's paint in every port). Mirrors the reference's
    /// `test_a_compound_shape_hits_its_evaluated_area`.
    #[test]
    fn a_compound_shape_hits_its_evaluated_area() {
        use super::painted_hit;
        use crate::geometry::element::{Color, CommonProps, Element, Fill, RectElem, Visibility};
        use crate::geometry::live::{CompoundOperation, CompoundShape, LiveVariant};
        let rect = |x: f64, w: f64| {
            std::rc::Rc::new(Element::Rect(RectElem {
                x, y: x, width: w, height: w, rx: 0.0, ry: 0.0,
                fill: Some(Fill::new(Color::BLACK)), stroke: None,
                common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
            }))
        };
        let cs = Element::Live(LiveVariant::CompoundShape(CompoundShape {
            operation: CompoundOperation::SubtractFront,
            operands: vec![rect(0.0, 40.0), rect(10.0, 20.0)],
            fill: Some(Fill::new(Color::BLACK)),
            stroke: None,
            common: CommonProps::default(),
        }));
        assert!(painted_hit(&cs, 5.0, 5.0, Visibility::Preview, &crate::geometry::live::NullResolver));
        assert!(!painted_hit(&cs, 20.0, 20.0, Visibility::Preview, &crate::geometry::live::NullResolver), "the hole");
    }

    #[test]
    fn a_compound_shape_holding_a_live_copy_resolves_box_hit_and_marquee() {
        use super::painted_hit;
        use crate::algorithms::hit_test::element_intersects_rect_with;
        use crate::document::id_index::{rebuild_id_index, IndexResolver};
        use crate::geometry::element::{resolved_bounds_with, Element, Visibility};
        use crate::geometry::svg::svg_to_document;
        let doc = svg_to_document(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="200pt" height="200pt" viewBox="0 0 200 200">
                <defs><rect id="p" x="80" y="10" width="40" height="30" fill="rgb(255,0,0)" stroke="none"/></defs>
                <g>
                    <g data-jas-live="compound_shape" data-jas-operation="union" fill="rgb(255,0,0)" stroke="none">
                        <use href="#p"/>
                        <rect x="10" y="10" width="20" height="20" fill="rgb(255,0,0)" stroke="none"/>
                    </g>
                </g>
            </svg>"##,
        );
        let cs = doc.layers[0].children().unwrap()[0].as_ref();
        let index = rebuild_id_index(&doc);
        let resolver = IndexResolver(&index);
        let b = resolved_bounds_with(cs, &resolver, Element::bounds).expect("compound bounds");
        assert!((b.0 - 10.0).abs() < 1e-6 && (b.1 - 10.0).abs() < 1e-6
            && (b.2 - 110.0).abs() < 1e-6 && (b.3 - 30.0).abs() < 1e-6, "got {b:?}");
        assert!(painted_hit(cs, 100.0, 25.0, Visibility::Preview, &resolver), "click inside live-copy operand");
        assert!(!painted_hit(cs, 55.0, 25.0, Visibility::Preview, &resolver), "gap between operands");
        assert!(element_intersects_rect_with(cs, 95.0, 20.0, 10.0, 10.0, &resolver), "marquee over live-copy operand");
    }

    #[test]
    fn tolerance_stays_three_doc_units_with_isolation_root() {
        use crate::document::document::Document;
        use crate::geometry::element::{Color, CommonProps, Element, GroupElem, LayerElem, RectElem, Stroke, Transform};
        use crate::interpreter::doc_primitives::hit_test_root;
        let hollow = std::rc::Rc::new(Element::Rect(RectElem {
            x: 10.0, y: 10.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: Some(Stroke::new(Color::BLACK, 2.0)),
            common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
        }));
        let grp = std::rc::Rc::new(Element::Group(GroupElem {
            children: vec![hollow],
            common: CommonProps { transform: Some(Transform::scale(10.0, 10.0)), ..CommonProps::default() },
            isolated_blending: false,
            knockout_group: false,
        }));
        let layer = Element::Layer(LayerElem {
            color: None,
            children: vec![grp],
            common: CommonProps::default(),
            isolated_blending: false,
            knockout_group: false,
        });
        let doc = Document { layers: vec![layer], ..Document::default() };
        let _g = register_document(doc);
        assert_eq!(hit_test_root(88.0, 150.0, &[0, 0]), Value::Path(vec![0, 0, 0]));
        assert_eq!(hit_test_root(85.0, 150.0, &[0, 0]), Value::Null);
    }
}
