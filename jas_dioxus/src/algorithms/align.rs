//! Align and distribute operations — per `transcripts/ALIGN.md`.
//!
//! This module owns the geometry of the 14 Align panel buttons.
//! Each operation reads a slice of selected elements plus an
//! [`AlignReference`] (selection bbox, artboard rectangle, or
//! designated key object) and returns a list of (path, Δx, Δy)
//! translations for the caller to apply.
//!
//! The module has no side effects. Callers (renderer.rs platform-
//! effect handlers) are responsible for taking a document
//! snapshot, appending the translations to each moved element's
//! transform, and committing the transaction.
//!
//! Use-preview-bounds mode is orthogonal: the caller chooses which
//! bbox function to pass in via [`BoundsFn`]. Elements with
//! `locked == true` contribute to the reference bbox math but do
//! not receive a translation, per ALIGN.md §Enable and disable
//! rules.

use crate::document::document::ElementPath;
use crate::geometry::element::{Bounds, Element};

/// Fixed reference a single Align / Distribute / Distribute
/// Spacing operation consults. Produced from `AppState.align_panel`
/// and the current tab's document state by the renderer-side
/// `align_reference_for(...)` (not yet implemented — see Stage 2h).
#[derive(Debug, Clone, PartialEq)]
pub enum AlignReference {
    /// Bounding box of the current selection, excluding locked
    /// elements that are fixed reference points anyway.
    Selection(Bounds),
    /// Active artboard rectangle.
    Artboard(Bounds),
    /// Designated key object — its own bbox plus the path so the
    /// caller can skip the key during the move phase.
    KeyObject {
        bbox: Bounds,
        path: ElementPath,
    },
}

impl AlignReference {
    pub fn bbox(&self) -> Bounds {
        match self {
            AlignReference::Selection(b) => *b,
            AlignReference::Artboard(b) => *b,
            AlignReference::KeyObject { bbox, .. } => *bbox,
        }
    }

    /// Path of the key object if this is key-object mode, else
    /// `None`. Used to skip the key during the move loop.
    pub fn key_path(&self) -> Option<&ElementPath> {
        match self {
            AlignReference::KeyObject { path, .. } => Some(path),
            _ => None,
        }
    }
}

/// Per-element translation emitted by an Align operation. The
/// caller applies `(dx, dy)` as a pre-pended translate onto the
/// element at `path`.
#[derive(Debug, Clone, PartialEq)]
pub struct AlignTranslation {
    pub path: ElementPath,
    pub dx: f64,
    pub dy: f64,
}

/// Bounds-lookup function. Pass [`preview_bounds`] when Use
/// Preview Bounds is checked in the panel menu; otherwise pass
/// [`geometric_bounds`]. See ALIGN.md §Bounding box selection.
///
/// A CLOSURE reference, not a bare `fn` pointer, because a document-level
/// caller must be able to capture an `ElementResolver` (RESOLVEDALIGN). Three
/// kinds carry no coordinates of their own — a symbol instance, a recorded and
/// a generated element — and a `fn` pointer cannot reach the index that says
/// where they are. Measured with a bare pointer: an instance whose true right
/// edge was 15 aligned as though it were 0, so Align Right moved it 110 instead
/// of 95.
///
/// Callers with no document (the conformance runner, which materialises plain
/// rects) pass [`preview_bounds`] / [`geometric_bounds`] unchanged.
pub type BoundsFn<'a> = &'a dyn Fn(&Element) -> Bounds;

/// Build a resolver-aware [`BoundsFn`] body: the resolved box for the kinds
/// whose geometry lives behind an id, `leaf` for everything else, and — for a
/// container — the union over members with the same rule.
///
/// An element that occupies nothing (a dangling instance) yields the degenerate
/// box at the origin — **exactly what it yielded before this change**, because
/// `union_bounds` sees only `Bounds` and cannot tell "resolved to nothing" from
/// "a genuinely zero-sized element". So the dangling case is deliberately
/// UNCHANGED and still pollutes an align union; only the RESOLVABLE case moves.
///
/// Left alone on purpose. Whether a shape that draws nothing should contribute
/// to an align union, or still receive a translation, is a question about
/// Align's contract that no measurement here answers — and this stone is about
/// instances that ARE on the canvas being treated as though they were not.
pub fn resolved_bounds(
    e: &Element,
    resolver: &dyn crate::geometry::live::ElementResolver,
    leaf: fn(&Element) -> Bounds,
) -> Bounds {
    crate::geometry::element::resolved_bounds_with(e, resolver, leaf)
        .unwrap_or((0.0, 0.0, 0.0, 0.0))
}

/// Bounds-lookup function that returns preview (stroke-inflated)
/// bounds — the existing `Element::bounds`.
pub fn preview_bounds(e: &Element) -> Bounds {
    e.bounds()
}

/// Bounds-lookup function that returns geometric (stroke-
/// exclusive) bounds. This is the default selected by the panel
/// menu Use Preview Bounds flag being off.
pub fn geometric_bounds(e: &Element) -> Bounds {
    e.geometric_bounds()
}

/// Union the bounding boxes of a slice of elements using the given
/// bounds function. Returns `(0, 0, 0, 0)` when the slice is empty.
pub fn union_bounds(
    elements: &[&Element],
    bounds_fn: BoundsFn,
) -> Bounds {
    if elements.is_empty() {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for e in elements {
        let (x, y, w, h) = bounds_fn(e);
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x + w);
        max_y = max_y.max(y + h);
    }
    (min_x, min_y, max_x - min_x, max_y - min_y)
}

/// Horizontal / vertical axis of an operation. A single operation
/// either moves elements horizontally or vertically, never both,
/// so an `Axis` flag keeps the algorithms generic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

/// Extract (min, max, center) along the given axis from a bbox.
pub fn axis_extent(bbox: Bounds, axis: Axis) -> (f64, f64, f64) {
    let (x, y, w, h) = bbox;
    match axis {
        Axis::Horizontal => (x, x + w, x + w / 2.0),
        Axis::Vertical => (y, y + h, y + h / 2.0),
    }
}

/// Position along an axis the operation wants to match. Used by
/// the 12 Align/Distribute buttons as "where on the bbox edge do I
/// read or write": left edge / center / right edge, analogously
/// top / vcenter / bottom for the vertical axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisAnchor {
    /// Min edge along the axis: left (horizontal) or top (vertical).
    Min,
    /// Midpoint along the axis.
    Center,
    /// Max edge along the axis: right (horizontal) or bottom (vertical).
    Max,
}

/// The anchor position of a bbox along a given axis.
pub fn anchor_position(bbox: Bounds, axis: Axis, anchor: AxisAnchor) -> f64 {
    let (lo, hi, mid) = axis_extent(bbox, axis);
    match anchor {
        AxisAnchor::Min => lo,
        AxisAnchor::Center => mid,
        AxisAnchor::Max => hi,
    }
}

/// Generic alignment driver used by the six public Align
/// operations. For each selected element whose bbox anchor differs
/// from the reference bbox anchor along the given axis, emit a
/// translation that moves it onto the target.
///
/// Elements whose path matches [`AlignReference::key_path`] are
/// skipped — the key object never moves, per ALIGN.md §Align To
/// target.
///
/// Zero-delta translations are omitted per the identity-value
/// rule in ALIGN.md §SVG attribute mapping.
pub fn align_along_axis(
    elements: &[(ElementPath, &Element)],
    reference: &AlignReference,
    axis: Axis,
    anchor: AxisAnchor,
    bounds_fn: BoundsFn,
) -> Vec<AlignTranslation> {
    let target = anchor_position(reference.bbox(), axis, anchor);
    let key_path = reference.key_path();
    let mut out = Vec::new();
    for (path, elem) in elements.iter() {
        if Some(path) == key_path {
            continue;
        }
        let elem_pos = anchor_position(bounds_fn(elem), axis, anchor);
        let delta = target - elem_pos;
        if delta == 0.0 {
            continue;
        }
        let (dx, dy) = match axis {
            Axis::Horizontal => (delta, 0.0),
            Axis::Vertical => (0.0, delta),
        };
        out.push(AlignTranslation { path: path.clone(), dx, dy });
    }
    out
}

/// ALIGN_LEFT_BUTTON. Move every non-key element so its left edge
/// coincides with the reference's left edge.
pub fn align_left(
    elements: &[(ElementPath, &Element)],
    reference: &AlignReference,
    bounds_fn: BoundsFn,
) -> Vec<AlignTranslation> {
    align_along_axis(elements, reference, Axis::Horizontal, AxisAnchor::Min, bounds_fn)
}

/// ALIGN_HORIZONTAL_CENTER_BUTTON. Move every non-key element so
/// its horizontal center coincides with the reference's.
pub fn align_horizontal_center(
    elements: &[(ElementPath, &Element)],
    reference: &AlignReference,
    bounds_fn: BoundsFn,
) -> Vec<AlignTranslation> {
    align_along_axis(elements, reference, Axis::Horizontal, AxisAnchor::Center, bounds_fn)
}

/// ALIGN_RIGHT_BUTTON. Move every non-key element so its right
/// edge coincides with the reference's right edge.
pub fn align_right(
    elements: &[(ElementPath, &Element)],
    reference: &AlignReference,
    bounds_fn: BoundsFn,
) -> Vec<AlignTranslation> {
    align_along_axis(elements, reference, Axis::Horizontal, AxisAnchor::Max, bounds_fn)
}

/// ALIGN_TOP_BUTTON. Move every non-key element so its top edge
/// coincides with the reference's top edge.
pub fn align_top(
    elements: &[(ElementPath, &Element)],
    reference: &AlignReference,
    bounds_fn: BoundsFn,
) -> Vec<AlignTranslation> {
    align_along_axis(elements, reference, Axis::Vertical, AxisAnchor::Min, bounds_fn)
}

/// ALIGN_VERTICAL_CENTER_BUTTON. Move every non-key element so
/// its vertical center coincides with the reference's.
pub fn align_vertical_center(
    elements: &[(ElementPath, &Element)],
    reference: &AlignReference,
    bounds_fn: BoundsFn,
) -> Vec<AlignTranslation> {
    align_along_axis(elements, reference, Axis::Vertical, AxisAnchor::Center, bounds_fn)
}

/// ALIGN_BOTTOM_BUTTON. Move every non-key element so its bottom
/// edge coincides with the reference's bottom edge.
pub fn align_bottom(
    elements: &[(ElementPath, &Element)],
    reference: &AlignReference,
    bounds_fn: BoundsFn,
) -> Vec<AlignTranslation> {
    align_along_axis(elements, reference, Axis::Vertical, AxisAnchor::Max, bounds_fn)
}

/// Generic driver for the six Distribute operations. Sorts the
/// selection by current anchor position along the axis, determines
/// the span from the [`AlignReference`] (extremal anchor for
/// Selection / KeyObject, artboard extent for Artboard), and emits
/// translations that place each element's anchor at an evenly-
/// spaced position within the span.
///
/// Distribute operations require at least 3 selected elements per
/// ALIGN.md §Enable and disable rules; fewer yields an empty
/// output. Elements matching the key path (if any) are skipped.
/// Zero-delta translations are omitted.
pub fn distribute_along_axis(
    elements: &[(ElementPath, &Element)],
    reference: &AlignReference,
    axis: Axis,
    anchor: AxisAnchor,
    bounds_fn: BoundsFn,
) -> Vec<AlignTranslation> {
    let n = elements.len();
    if n < 3 {
        return Vec::new();
    }
    // Annotate each element with its current anchor position then
    // sort by that position so distribution is monotonic along the
    // axis. We keep the original index so we can emit translations
    // in the input order.
    let mut indexed: Vec<(usize, f64)> = elements
        .iter()
        .enumerate()
        .map(|(i, (_, e))| (i, anchor_position(bounds_fn(e), axis, anchor)))
        .collect();
    indexed.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));

    let (min_anchor, max_anchor) = match reference {
        AlignReference::Selection(_) | AlignReference::KeyObject { .. } => {
            (indexed.first().unwrap().1, indexed.last().unwrap().1)
        }
        AlignReference::Artboard(bbox) => {
            let (lo, hi, _) = axis_extent(*bbox, axis);
            (lo, hi)
        }
    };

    let key_path = reference.key_path();
    let mut out: Vec<AlignTranslation> = Vec::new();
    for (sorted_idx, (original_idx, current_anchor)) in indexed.iter().enumerate() {
        let t = sorted_idx as f64 / (n as f64 - 1.0);
        let new_anchor = min_anchor + (max_anchor - min_anchor) * t;
        let delta = new_anchor - current_anchor;
        if delta == 0.0 {
            continue;
        }
        let (path, _) = &elements[*original_idx];
        if Some(path) == key_path {
            continue;
        }
        let (dx, dy) = match axis {
            Axis::Horizontal => (delta, 0.0),
            Axis::Vertical => (0.0, delta),
        };
        out.push(AlignTranslation { path: path.clone(), dx, dy });
    }
    // Emit translations in the input order for predictability.
    out.sort_by_key(|t| t.path.clone());
    out
}

/// DISTRIBUTE_LEFT_BUTTON. Redistribute left-edge anchors evenly
/// across the reference extent along the horizontal axis.
pub fn distribute_left(
    elements: &[(ElementPath, &Element)],
    reference: &AlignReference,
    bounds_fn: BoundsFn,
) -> Vec<AlignTranslation> {
    distribute_along_axis(elements, reference, Axis::Horizontal, AxisAnchor::Min, bounds_fn)
}

/// DISTRIBUTE_HORIZONTAL_CENTER_BUTTON. Redistribute horizontal
/// centers evenly along the horizontal axis.
pub fn distribute_horizontal_center(
    elements: &[(ElementPath, &Element)],
    reference: &AlignReference,
    bounds_fn: BoundsFn,
) -> Vec<AlignTranslation> {
    distribute_along_axis(elements, reference, Axis::Horizontal, AxisAnchor::Center, bounds_fn)
}

/// DISTRIBUTE_RIGHT_BUTTON. Redistribute right-edge anchors
/// evenly along the horizontal axis.
pub fn distribute_right(
    elements: &[(ElementPath, &Element)],
    reference: &AlignReference,
    bounds_fn: BoundsFn,
) -> Vec<AlignTranslation> {
    distribute_along_axis(elements, reference, Axis::Horizontal, AxisAnchor::Max, bounds_fn)
}

/// DISTRIBUTE_TOP_BUTTON. Redistribute top-edge anchors evenly
/// along the vertical axis.
pub fn distribute_top(
    elements: &[(ElementPath, &Element)],
    reference: &AlignReference,
    bounds_fn: BoundsFn,
) -> Vec<AlignTranslation> {
    distribute_along_axis(elements, reference, Axis::Vertical, AxisAnchor::Min, bounds_fn)
}

/// DISTRIBUTE_VERTICAL_CENTER_BUTTON. Redistribute vertical
/// centers evenly along the vertical axis.
pub fn distribute_vertical_center(
    elements: &[(ElementPath, &Element)],
    reference: &AlignReference,
    bounds_fn: BoundsFn,
) -> Vec<AlignTranslation> {
    distribute_along_axis(elements, reference, Axis::Vertical, AxisAnchor::Center, bounds_fn)
}

/// DISTRIBUTE_BOTTOM_BUTTON. Redistribute bottom-edge anchors
/// evenly along the vertical axis.
pub fn distribute_bottom(
    elements: &[(ElementPath, &Element)],
    reference: &AlignReference,
    bounds_fn: BoundsFn,
) -> Vec<AlignTranslation> {
    distribute_along_axis(elements, reference, Axis::Vertical, AxisAnchor::Max, bounds_fn)
}

/// Generic driver for the two Distribute Spacing operations. Sorts
/// the selection along the axis by min-edge and equalises the gaps
/// between consecutive bboxes.
///
/// Behaviour depends on `explicit_gap`:
/// - `None` (average mode): the two extremal elements hold their
///   positions; interior gaps average to (span − Σ element sizes)
///   / (n − 1). Used when the panel has no key object.
/// - `Some(gap)` (explicit mode): the key object holds its
///   position; other elements are placed so every consecutive pair
///   has exactly `gap` points of space between them. Requires a
///   key object reference — returns an empty output otherwise.
///
/// Fewer than 3 selected elements yield an empty output per
/// ALIGN.md §Enable and disable rules. Key objects are skipped.
/// Zero-delta translations are omitted.
pub fn distribute_spacing_along_axis(
    elements: &[(ElementPath, &Element)],
    reference: &AlignReference,
    axis: Axis,
    explicit_gap: Option<f64>,
    bounds_fn: BoundsFn,
) -> Vec<AlignTranslation> {
    let n = elements.len();
    if n < 3 {
        return Vec::new();
    }

    // Axis range (lo, hi) for each element, tagged with its
    // original index for path lookup.
    let mut sorted: Vec<(usize, f64, f64)> = elements
        .iter()
        .enumerate()
        .map(|(i, (_, e))| {
            let (lo, hi, _) = axis_extent(bounds_fn(e), axis);
            (i, lo, hi)
        })
        .collect();
    sorted.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    if explicit_gap.is_none() {
        // The two that hold: the one that begins first, and of the others the one that ends last.
        let mut end = 1usize;
        for k in 2..n {
            if sorted[k].2 >= sorted[end].2 {
                end = k;
            }
        }
        let last = sorted.remove(end);
        sorted.push(last);
    }

    // Compute each element's target min position along the axis.
    let new_mins: Vec<f64> = match explicit_gap {
        Some(gap) => {
            // Explicit mode: walk from the key object outward.
            let Some(key_path) = reference.key_path() else {
                return Vec::new();
            };
            let Some(key_original_idx) = elements.iter().position(|(p, _)| p == key_path) else {
                return Vec::new();
            };
            let Some(key_sorted_idx) = sorted.iter().position(|(oi, _, _)| *oi == key_original_idx) else {
                return Vec::new();
            };
            let mut positions: Vec<f64> = vec![0.0; n];
            positions[key_sorted_idx] = sorted[key_sorted_idx].1;
            // Walk forward: each element's min = previous element's
            // (new) max + gap.
            for i in (key_sorted_idx + 1)..n {
                let prev_size = sorted[i - 1].2 - sorted[i - 1].1;
                positions[i] = positions[i - 1] + prev_size + gap;
            }
            // Walk backward: each element's max = next element's
            // (new) min − gap; so its min = next.min − gap − size.
            for i in (0..key_sorted_idx).rev() {
                let size = sorted[i].2 - sorted[i].1;
                positions[i] = positions[i + 1] - gap - size;
            }
            positions
        }
        None => {
            // Average mode: first and last hold; gap = (span − Σ
            // sizes) / (n − 1).
            let total_span = sorted[n - 1].2 - sorted[0].1;
            let total_sizes: f64 = sorted.iter().map(|(_, lo, hi)| hi - lo).sum();
            let gap = (total_span - total_sizes) / (n as f64 - 1.0);
            let mut positions: Vec<f64> = Vec::with_capacity(n);
            let mut cursor = sorted[0].1;
            for (_, lo, hi) in sorted.iter() {
                positions.push(cursor);
                cursor += (hi - lo) + gap;
            }
            positions
        }
    };

    let key_path = reference.key_path();
    let mut out: Vec<AlignTranslation> = Vec::new();
    for (sorted_idx, (original_idx, old_min, _)) in sorted.iter().enumerate() {
        let delta = new_mins[sorted_idx] - old_min;
        if delta == 0.0 {
            continue;
        }
        let (path, _) = &elements[*original_idx];
        if Some(path) == key_path {
            continue;
        }
        let (dx, dy) = match axis {
            Axis::Horizontal => (delta, 0.0),
            Axis::Vertical => (0.0, delta),
        };
        out.push(AlignTranslation { path: path.clone(), dx, dy });
    }
    out.sort_by_key(|t| t.path.clone());
    out
}

/// DISTRIBUTE_VERTICAL_SPACING_BUTTON. Equalise vertical gaps
/// between consecutive elements' bboxes. See
/// [`distribute_spacing_along_axis`] for explicit / average mode
/// semantics.
pub fn distribute_vertical_spacing(
    elements: &[(ElementPath, &Element)],
    reference: &AlignReference,
    explicit_gap: Option<f64>,
    bounds_fn: BoundsFn,
) -> Vec<AlignTranslation> {
    distribute_spacing_along_axis(elements, reference, Axis::Vertical, explicit_gap, bounds_fn)
}

/// DISTRIBUTE_HORIZONTAL_SPACING_BUTTON. Equalise horizontal gaps
/// between consecutive elements' bboxes. Semantics parallel
/// [`distribute_vertical_spacing`] along the horizontal axis.
pub fn distribute_horizontal_spacing(
    elements: &[(ElementPath, &Element)],
    reference: &AlignReference,
    explicit_gap: Option<f64>,
    bounds_fn: BoundsFn,
) -> Vec<AlignTranslation> {
    distribute_spacing_along_axis(elements, reference, Axis::Horizontal, explicit_gap, bounds_fn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::element::{EllipseElem, CommonProps, Color, Fill, RectElem};
    use std::rc::Rc;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Element {
        Element::Rect(RectElem {
            x, y, width: w, height: h, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)),
            stroke: None,
            common: CommonProps::default(),
                    fill_gradient: None,
            stroke_gradient: None,
        })
    }

    fn circle(cx: f64, cy: f64, r: f64) -> Element {
        Element::Ellipse(EllipseElem {
            cx, cy, rx: r, ry: r,
            fill: Some(Fill::new(Color::BLACK)),
            stroke: None,
            common: CommonProps::default(),
                    fill_gradient: None,
            stroke_gradient: None,
        })
    }

    #[test]
    fn union_bounds_empty_returns_zero() {
        let b = union_bounds(&[], &geometric_bounds);
        assert_eq!(b, (0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn union_bounds_single_element() {
        let r = rect(10.0, 20.0, 30.0, 40.0);
        let b = union_bounds(&[&r], &geometric_bounds);
        assert_eq!(b, (10.0, 20.0, 30.0, 40.0));
    }

    #[test]
    fn union_bounds_three_elements_spans_all() {
        let r1 = rect(0.0, 0.0, 10.0, 10.0);
        let r2 = rect(20.0, 5.0, 10.0, 10.0);
        let c = circle(50.0, 50.0, 10.0);
        let b = union_bounds(&[&r1, &r2, &c], &geometric_bounds);
        assert_eq!(b, (0.0, 0.0, 60.0, 60.0));
    }

    #[test]
    fn axis_extent_horizontal() {
        let (lo, hi, mid) = axis_extent((10.0, 20.0, 40.0, 60.0), Axis::Horizontal);
        assert_eq!(lo, 10.0);
        assert_eq!(hi, 50.0);
        assert_eq!(mid, 30.0);
    }

    #[test]
    fn axis_extent_vertical() {
        let (lo, hi, mid) = axis_extent((10.0, 20.0, 40.0, 60.0), Axis::Vertical);
        assert_eq!(lo, 20.0);
        assert_eq!(hi, 80.0);
        assert_eq!(mid, 50.0);
    }

    #[test]
    fn anchor_position_min_center_max() {
        let bbox = (10.0, 20.0, 40.0, 60.0);
        assert_eq!(anchor_position(bbox, Axis::Horizontal, AxisAnchor::Min), 10.0);
        assert_eq!(anchor_position(bbox, Axis::Horizontal, AxisAnchor::Center), 30.0);
        assert_eq!(anchor_position(bbox, Axis::Horizontal, AxisAnchor::Max), 50.0);
        assert_eq!(anchor_position(bbox, Axis::Vertical, AxisAnchor::Min), 20.0);
        assert_eq!(anchor_position(bbox, Axis::Vertical, AxisAnchor::Center), 50.0);
        assert_eq!(anchor_position(bbox, Axis::Vertical, AxisAnchor::Max), 80.0);
    }

    #[test]
    fn align_reference_bbox_unpacks_each_variant() {
        let b = (1.0, 2.0, 3.0, 4.0);
        assert_eq!(AlignReference::Selection(b).bbox(), b);
        assert_eq!(AlignReference::Artboard(b).bbox(), b);
        assert_eq!(
            AlignReference::KeyObject { bbox: b, path: vec![0] }.bbox(),
            b,
        );
    }

    #[test]
    fn align_reference_key_path_only_for_key_object() {
        let b = (0.0, 0.0, 10.0, 10.0);
        assert!(AlignReference::Selection(b).key_path().is_none());
        assert!(AlignReference::Artboard(b).key_path().is_none());
        let r = AlignReference::KeyObject { bbox: b, path: vec![0, 2] };
        assert_eq!(r.key_path(), Some(&vec![0, 2]));
    }

    #[test]
    fn preview_bounds_matches_element_bounds() {
        let r = rect(10.0, 20.0, 30.0, 40.0);
        assert_eq!(preview_bounds(&r), r.bounds());
    }

    #[test]
    fn geometric_bounds_matches_element_geometric_bounds() {
        let r = rect(10.0, 20.0, 30.0, 40.0);
        assert_eq!(geometric_bounds(&r), r.geometric_bounds());
    }

    // Guard against Rc references being necessary — silence unused
    // Rc import warning by touching it here.
    #[test]
    fn rc_is_usable() {
        let _rc: Rc<Element> = Rc::new(rect(0.0, 0.0, 1.0, 1.0));
    }

    // ── align operations ─────────────────────────────────────

    fn selection_ref(bbox: Bounds) -> AlignReference {
        AlignReference::Selection(bbox)
    }

    /// Convenience: three rects at x=10, 30, 60 with width 10 each,
    /// forming a selection bbox of (10, 0, 60, 10).
    fn three_rects() -> [Element; 3] {
        [
            rect(10.0, 0.0, 10.0, 10.0),
            rect(30.0, 0.0, 10.0, 10.0),
            rect(60.0, 0.0, 10.0, 10.0),
        ]
    }

    fn ref_selection_of(elems: &[Element]) -> AlignReference {
        let refs: Vec<&Element> = elems.iter().collect();
        selection_ref(union_bounds(&refs, &geometric_bounds))
    }

    fn pair(path: Vec<usize>, e: &Element) -> (ElementPath, &Element) {
        (path, e)
    }

    #[test]
    fn align_left_moves_two_rects_to_left_edge() {
        let rs = three_rects();
        let r = ref_selection_of(&rs);
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
            pair(vec![2], &rs[2]),
        ];
        let out = align_left(&input, &r, &geometric_bounds);
        // First rect already at x=10 (the selection left); omitted.
        // Second moves from 30 to 10 (Δ -20); third from 60 to 10 (Δ -50).
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], AlignTranslation { path: vec![1], dx: -20.0, dy: 0.0 });
        assert_eq!(out[1], AlignTranslation { path: vec![2], dx: -50.0, dy: 0.0 });
    }

    #[test]
    fn align_right_moves_to_right_edge() {
        let rs = three_rects();
        let r = ref_selection_of(&rs);
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
            pair(vec![2], &rs[2]),
        ];
        let out = align_right(&input, &r, &geometric_bounds);
        // Right edge target = 70. Rect[0] at 20 → Δ +50.
        // Rect[1] at 40 → Δ +30. Rect[2] already at 70 → omitted.
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].dx, 50.0);
        assert_eq!(out[1].dx, 30.0);
    }

    #[test]
    fn align_horizontal_center_moves_to_midpoint() {
        let rs = three_rects();
        let r = ref_selection_of(&rs);
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
            pair(vec![2], &rs[2]),
        ];
        let out = align_horizontal_center(&input, &r, &geometric_bounds);
        // Center target = 40. Rect[0] center 15 → Δ +25.
        // Rect[1] center 35 → Δ +5. Rect[2] center 65 → Δ -25.
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].dx, 25.0);
        assert_eq!(out[1].dx, 5.0);
        assert_eq!(out[2].dx, -25.0);
    }

    #[test]
    fn align_top_only_affects_y() {
        let rs = [
            rect(0.0, 10.0, 10.0, 10.0),
            rect(20.0, 30.0, 10.0, 10.0),
            rect(40.0, 50.0, 10.0, 10.0),
        ];
        let r = ref_selection_of(&rs);
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
            pair(vec![2], &rs[2]),
        ];
        let out = align_top(&input, &r, &geometric_bounds);
        for t in &out {
            assert_eq!(t.dx, 0.0);
        }
        assert_eq!(out.len(), 2); // first already at top
    }

    #[test]
    fn align_vertical_center_moves_to_midline() {
        let rs = [
            rect(0.0, 0.0, 10.0, 10.0),
            rect(20.0, 20.0, 10.0, 10.0),
        ];
        let r = ref_selection_of(&rs);
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
        ];
        let out = align_vertical_center(&input, &r, &geometric_bounds);
        // Vertical center target = 15. Rect[0] cy 5 → Δ +10.
        // Rect[1] cy 25 → Δ -10.
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].dy, 10.0);
        assert_eq!(out[1].dy, -10.0);
    }

    #[test]
    fn align_bottom_moves_to_bottom_edge() {
        let rs = [
            rect(0.0, 0.0, 10.0, 20.0),
            rect(20.0, 0.0, 10.0, 10.0),
        ];
        let r = ref_selection_of(&rs);
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
        ];
        let out = align_bottom(&input, &r, &geometric_bounds);
        // Bottom edge target = 20. Rect[0] bottom 20 → omitted.
        // Rect[1] bottom 10 → Δ +10.
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].path, vec![1]);
        assert_eq!(out[0].dy, 10.0);
    }

    #[test]
    fn align_left_with_key_object_does_not_move_key() {
        let rs = three_rects();
        let key_path = vec![1];
        let r = AlignReference::KeyObject {
            bbox: rs[1].geometric_bounds(),
            path: key_path.clone(),
        };
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
            pair(vec![2], &rs[2]),
        ];
        let out = align_left(&input, &r, &geometric_bounds);
        // The key (path=[1]) never appears in the output. Others
        // align to the key's left edge (x=30).
        for t in &out {
            assert_ne!(t.path, key_path);
        }
        // Rect[0] moves 10 → 30 = Δ +20; Rect[2] moves 60 → 30 = Δ -30.
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], AlignTranslation { path: vec![0], dx: 20.0, dy: 0.0 });
        assert_eq!(out[1], AlignTranslation { path: vec![2], dx: -30.0, dy: 0.0 });
    }

    #[test]
    fn align_left_empty_input_yields_empty_output() {
        let r = selection_ref((0.0, 0.0, 10.0, 10.0));
        let out = align_left(&[], &r, &geometric_bounds);
        assert!(out.is_empty());
    }

    // ── distribute operations ────────────────────────────────

    #[test]
    fn distribute_requires_at_least_three_elements() {
        let rs = [
            rect(0.0, 0.0, 10.0, 10.0),
            rect(50.0, 0.0, 10.0, 10.0),
        ];
        let r = ref_selection_of(&rs);
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
        ];
        assert!(distribute_left(&input, &r, &geometric_bounds).is_empty());
    }

    #[test]
    fn distribute_left_already_even_emits_no_translations() {
        let rs = [
            rect(0.0, 0.0, 10.0, 10.0),
            rect(50.0, 0.0, 10.0, 10.0),
            rect(100.0, 0.0, 10.0, 10.0),
        ];
        let r = ref_selection_of(&rs);
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
            pair(vec![2], &rs[2]),
        ];
        assert!(distribute_left(&input, &r, &geometric_bounds).is_empty());
    }

    #[test]
    fn distribute_left_uneven_moves_middle_to_center() {
        let rs = [
            rect(0.0, 0.0, 10.0, 10.0),
            rect(30.0, 0.0, 10.0, 10.0),
            rect(100.0, 0.0, 10.0, 10.0),
        ];
        let r = ref_selection_of(&rs);
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
            pair(vec![2], &rs[2]),
        ];
        let out = distribute_left(&input, &r, &geometric_bounds);
        // Span [0, 100]; middle element's target left = 50; Δ = +20.
        // Extremals hold (first at 0, last at 100).
        assert_eq!(out.len(), 1);
        assert_eq!(out[0], AlignTranslation { path: vec![1], dx: 20.0, dy: 0.0 });
    }

    #[test]
    fn distribute_horizontal_center_evenly_spaces_centers() {
        let rs = [
            rect(0.0, 0.0, 10.0, 10.0),   // center x = 5
            rect(20.0, 0.0, 10.0, 10.0),  // center x = 25
            rect(100.0, 0.0, 10.0, 10.0), // center x = 105
        ];
        let r = ref_selection_of(&rs);
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
            pair(vec![2], &rs[2]),
        ];
        let out = distribute_horizontal_center(&input, &r, &geometric_bounds);
        // Span of centers [5, 105]; middle target = 55; Δ = +30.
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].path, vec![1]);
        assert_eq!(out[0].dx, 30.0);
    }

    #[test]
    fn distribute_right_distributes_right_edges() {
        let rs = [
            rect(0.0, 0.0, 10.0, 10.0),   // right = 10
            rect(20.0, 0.0, 10.0, 10.0),  // right = 30
            rect(100.0, 0.0, 10.0, 10.0), // right = 110
        ];
        let r = ref_selection_of(&rs);
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
            pair(vec![2], &rs[2]),
        ];
        let out = distribute_right(&input, &r, &geometric_bounds);
        // Span of right edges [10, 110]; middle target = 60; Δ = +30.
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].path, vec![1]);
        assert_eq!(out[0].dx, 30.0);
    }

    #[test]
    fn distribute_top_moves_only_y() {
        let rs = [
            rect(0.0, 0.0, 10.0, 10.0),
            rect(5.0, 30.0, 10.0, 10.0),
            rect(10.0, 100.0, 10.0, 10.0),
        ];
        let r = ref_selection_of(&rs);
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
            pair(vec![2], &rs[2]),
        ];
        let out = distribute_top(&input, &r, &geometric_bounds);
        // Span of top edges [0, 100]; middle target = 50; Δ = +20.
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].path, vec![1]);
        assert_eq!(out[0].dx, 0.0);
        assert_eq!(out[0].dy, 20.0);
    }

    #[test]
    fn distribute_handles_unsorted_input() {
        // Input in reverse order — algorithm sorts internally.
        let rs = [
            rect(100.0, 0.0, 10.0, 10.0),
            rect(30.0, 0.0, 10.0, 10.0),
            rect(0.0, 0.0, 10.0, 10.0),
        ];
        let r = ref_selection_of(&rs);
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
            pair(vec![2], &rs[2]),
        ];
        let out = distribute_left(&input, &r, &geometric_bounds);
        // Span [0, 100]; middle element (rs[1], x=30) → target=50, Δ=+20.
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].path, vec![1]);
        assert_eq!(out[0].dx, 20.0);
    }

    #[test]
    fn distribute_artboard_reference_uses_artboard_extent() {
        let rs = [
            rect(20.0, 0.0, 10.0, 10.0),   // left = 20
            rect(40.0, 0.0, 10.0, 10.0),   // left = 40
            rect(60.0, 0.0, 10.0, 10.0),   // left = 60
        ];
        let artboard = (0.0, 0.0, 200.0, 100.0);
        let r = AlignReference::Artboard(artboard);
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
            pair(vec![2], &rs[2]),
        ];
        let out = distribute_left(&input, &r, &geometric_bounds);
        // Span is the artboard [0, 200]. Targets are 0, 100, 200.
        // Deltas: −20, +60, +140.
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].dx, -20.0);
        assert_eq!(out[1].dx, 60.0);
        assert_eq!(out[2].dx, 140.0);
    }

    #[test]
    fn distribute_vertical_center_with_key_skips_key() {
        let rs = [
            rect(0.0, 0.0, 10.0, 10.0),   // vcenter = 5
            rect(0.0, 30.0, 10.0, 10.0),  // vcenter = 35
            rect(0.0, 100.0, 10.0, 10.0), // vcenter = 105
        ];
        let key_path = vec![1];
        let r = AlignReference::KeyObject {
            bbox: rs[1].geometric_bounds(),
            path: key_path.clone(),
        };
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
            pair(vec![2], &rs[2]),
        ];
        let out = distribute_vertical_center(&input, &r, &geometric_bounds);
        // Key (rs[1]) must never move.
        for t in &out {
            assert_ne!(t.path, key_path);
        }
    }

    // ── distribute-spacing operations ────────────────────────

    #[test]
    fn distribute_spacing_requires_at_least_three_elements() {
        let rs = [
            rect(0.0, 0.0, 10.0, 10.0),
            rect(50.0, 0.0, 10.0, 10.0),
        ];
        let r = ref_selection_of(&rs);
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
        ];
        assert!(distribute_horizontal_spacing(&input, &r, None, &geometric_bounds).is_empty());
    }

    #[test]
    fn distribute_horizontal_spacing_average_equalises_gaps() {
        // Rects widths 10 each; total span 0..100. Sum of sizes
        // 30. Gap = (100 − 30) / 2 = 35 pt.
        let rs = [
            rect(0.0, 0.0, 10.0, 10.0),
            rect(20.0, 0.0, 10.0, 10.0),   // gap from [0] = 10 pt (should become 35)
            rect(90.0, 0.0, 10.0, 10.0),   // span ends at 100
        ];
        let r = ref_selection_of(&rs);
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
            pair(vec![2], &rs[2]),
        ];
        let out = distribute_horizontal_spacing(&input, &r, None, &geometric_bounds);
        // Expected new positions: 0, 45, 90.
        // rs[0] at 0 (no move), rs[1] 20 → 45 (Δ +25), rs[2] at 90 (no move).
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].path, vec![1]);
        assert_eq!(out[0].dx, 25.0);
    }

    #[test]
    fn distribute_vertical_spacing_average_equalises_gaps() {
        let rs = [
            rect(0.0, 0.0, 10.0, 10.0),
            rect(0.0, 20.0, 10.0, 10.0),
            rect(0.0, 90.0, 10.0, 10.0),
        ];
        let r = ref_selection_of(&rs);
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
            pair(vec![2], &rs[2]),
        ];
        let out = distribute_vertical_spacing(&input, &r, None, &geometric_bounds);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].path, vec![1]);
        assert_eq!(out[0].dy, 25.0);
    }

    #[test]
    fn distribute_spacing_explicit_without_key_returns_empty() {
        let rs = [
            rect(0.0, 0.0, 10.0, 10.0),
            rect(50.0, 0.0, 10.0, 10.0),
            rect(100.0, 0.0, 10.0, 10.0),
        ];
        let r = ref_selection_of(&rs); // Selection ref, no key.
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
            pair(vec![2], &rs[2]),
        ];
        // Explicit gap without key object — no-op.
        let out = distribute_horizontal_spacing(&input, &r, Some(12.0), &geometric_bounds);
        assert!(out.is_empty());
    }

    #[test]
    fn distribute_horizontal_spacing_explicit_applies_exact_gap() {
        // Three rects widths 10; key is the middle one. Explicit
        // gap 20. Expected new positions: rs[0] at key.min − 20 −
        // 10 = key_min − 30; rs[2] at key.max + 20 = key_max + 20.
        let rs = [
            rect(0.0, 0.0, 10.0, 10.0),    // left = 0
            rect(100.0, 0.0, 10.0, 10.0),  // middle key, stays
            rect(200.0, 0.0, 10.0, 10.0),  // right = 200
        ];
        let key_path = vec![1];
        let r = AlignReference::KeyObject {
            bbox: rs[1].geometric_bounds(),
            path: key_path.clone(),
        };
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
            pair(vec![2], &rs[2]),
        ];
        let out = distribute_horizontal_spacing(&input, &r, Some(20.0), &geometric_bounds);
        // Key (rs[1]) at left=100; no move for key.
        // rs[0]: new left = 100 − 20 − 10 = 70; old 0; Δ +70.
        // rs[2]: new left = 110 + 20 = 130; old 200; Δ −70.
        assert_eq!(out.len(), 2);
        // Output is sorted by path.
        assert_eq!(out[0].path, vec![0]);
        assert_eq!(out[0].dx, 70.0);
        assert_eq!(out[1].path, vec![2]);
        assert_eq!(out[1].dx, -70.0);
    }

    #[test]
    fn distribute_spacing_explicit_zero_gap_makes_elements_touch() {
        let rs = [
            rect(0.0, 0.0, 10.0, 10.0),
            rect(100.0, 0.0, 10.0, 10.0),  // key
            rect(200.0, 0.0, 10.0, 10.0),
        ];
        let key_path = vec![1];
        let r = AlignReference::KeyObject {
            bbox: rs[1].geometric_bounds(),
            path: key_path.clone(),
        };
        let input = vec![
            pair(vec![0], &rs[0]),
            pair(vec![1], &rs[1]),
            pair(vec![2], &rs[2]),
        ];
        let out = distribute_horizontal_spacing(&input, &r, Some(0.0), &geometric_bounds);
        // rs[0] new left = 100 − 10 = 90; Δ +90.
        // rs[2] new left = 110; Δ −90.
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].dx, 90.0);
        assert_eq!(out[1].dx, -90.0);
    }
}

#[cfg(test)]
mod resolvedalign {
    use super::*;
    use crate::document::id_index::{rebuild_id_index, IndexResolver};
    use crate::document::document::Document;
    use crate::geometry::element::{CommonProps, Element, LayerElem, RectElem};
    use crate::geometry::live::{ElementRef, LiveVariant, ReferenceElem};
    use std::rc::Rc;

    fn rect(x: f64, y: f64, w: f64, h: f64, id: Option<&str>) -> Element {
        Element::Rect(RectElem {
            x, y, width: w, height: h, rx: 0.0, ry: 0.0,
            fill: None, stroke: None, fill_gradient: None, stroke_gradient: None,
            common: CommonProps { id: id.map(str::to_string), ..CommonProps::default() },
        })
    }

    /// Master rect at (5,7,10,20) -> right edge 15. Instance of it, plus an
    /// anchor rect at (100,100,10,10) -> right edge 110.
    fn scene() -> (Document, Element, Element) {
        let instance = Element::Live(LiveVariant::Reference(ReferenceElem::new(
            ElementRef("m1".into()),
            CommonProps { id: Some("i1".into()), ..CommonProps::default() },
        )));
        let anchor = rect(100.0, 100.0, 10.0, 10.0, None);
        let mut doc = Document::default();
        doc.symbols.push(rect(5.0, 7.0, 10.0, 20.0, Some("m1")));
        doc.layers = vec![Element::Layer(LayerElem {
            children: vec![Rc::new(instance.clone()), Rc::new(anchor.clone())],
            isolated_blending: false, knockout_group: false,
            common: CommonProps::default(),
            color: None, prints: true,
        })];
        (doc, instance, anchor)
    }

    #[test]
    fn align_right_moves_a_symbol_instance_by_its_drawn_edge() {
        // MEASURED before the repair: union (0,0,110,110) and dx = 110.0.
        // The instance's right edge is 15, the reference's is 110, so the only
        // honest translation is 95. The old answer treated a shape sitting at
        // (5,7) as though it were a point at the origin.
        let (doc, instance, anchor) = scene();
        let index = rebuild_id_index(&doc);
        let resolver = IndexResolver(&index);
        let bf = |e: &Element| resolved_bounds(e, &resolver, Element::geometric_bounds);

        let refs: Vec<&Element> = vec![&instance, &anchor];
        let u = union_bounds(&refs, &bf);
        for (g, w) in [(u.0, 5.0), (u.1, 7.0), (u.2, 105.0), (u.3, 103.0)] {
            assert!((g - w).abs() < 1e-9, "union: expected (5,7,105,103), got {u:?}");
        }

        let els: Vec<(ElementPath, &Element)> =
            vec![(vec![0, 0], &instance), (vec![0, 1], &anchor)];
        let t = align_right(&els, &AlignReference::Selection(u), &bf);
        assert_eq!(t.len(), 1, "only the instance moves: {t:?}");
        assert_eq!(t[0].path, vec![0, 0]);
        assert!((t[0].dx - 95.0).abs() < 1e-9, "expected dx 95, got {:?}", t[0]);
        assert_eq!(t[0].dy, 0.0);
    }

    #[test]
    fn preview_mode_still_inflates_a_stroked_leaf_inside_a_group() {
        // The trap this nearly walked into: wrapping the resolver around a
        // HARD-CODED geometric leaf would fix the instance and silently drop
        // stroke inflation from every stroked element inside a group. The leaf
        // is a parameter for exactly this reason, so the two modes still differ.
        let mut stroked = rect(0.0, 0.0, 10.0, 10.0, None);
        if let Element::Rect(r) = &mut stroked {
            r.stroke = Some(crate::geometry::element::Stroke::new(
                crate::geometry::element::Color::new(0.0, 0.0, 0.0, 1.0), 4.0,
            ));
        }
        let group = Element::Group(crate::geometry::element::GroupElem {
            children: vec![Rc::new(stroked)],
            isolated_blending: false, knockout_group: false,
            common: CommonProps::default(),
        });
        let doc = Document::default();
        let index = rebuild_id_index(&doc);
        let resolver = IndexResolver(&index);

        let geo = resolved_bounds(&group, &resolver, Element::geometric_bounds);
        let prev = resolved_bounds(&group, &resolver, Element::bounds);
        assert_eq!(geo, (0.0, 0.0, 10.0, 10.0));
        assert_eq!(prev, (-2.0, -2.0, 14.0, 14.0), "preview must still inflate by half the 4pt stroke");
    }

    #[test]
    fn the_resolverless_bounds_fns_are_unchanged() {
        // The conformance runner has no document and passes these directly;
        // they must keep answering exactly what they always did.
        let r = rect(1.0, 2.0, 3.0, 4.0, None);
        assert_eq!(preview_bounds(&r), r.bounds());
        assert_eq!(geometric_bounds(&r), r.geometric_bounds());
        let inst = Element::Live(LiveVariant::Reference(ReferenceElem::new(
            ElementRef("m1".into()), CommonProps::default(),
        )));
        assert_eq!(geometric_bounds(&inst), (0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn distribute_spacing_extremal_corpus() {
        let raw = include_str!(concat!(
            "../../../test_fixtures/",
            "algorithms/distribute_spacing_extremal.json"
        ));
        let data: serde_json::Value =
            serde_json::from_str(raw).expect("valid distribute_spacing_extremal.json");
        for v in data["vectors"].as_array().unwrap() {
            let name = v["name"].as_str().unwrap();
            let op = v["op"].as_str().unwrap();
            let rects: Vec<Element> = v["rects"]
                .as_array().unwrap()
                .iter()
                .map(|r| {
                    let a = r.as_array().unwrap();
                    rect(
                        a[0].as_f64().unwrap(),
                        a[1].as_f64().unwrap(),
                        a[2].as_f64().unwrap(),
                        a[3].as_f64().unwrap(),
                        None,
                    )
                })
                .collect();
            let pairs: Vec<(ElementPath, &Element)> =
                rects.iter().enumerate().map(|(i, e)| (vec![i], e)).collect();
            let bounds_fn: BoundsFn = if v["use_preview_bounds"].as_bool().unwrap_or(false) {
                &preview_bounds
            } else {
                &geometric_bounds
            };
            let ref_kind = v["reference"]["kind"].as_str().unwrap_or("selection");
            let reference = match ref_kind {
                "key_object" => {
                    let idx = v["reference"]["index"].as_u64().unwrap() as usize;
                    AlignReference::KeyObject {
                        bbox: bounds_fn(&rects[idx]),
                        path: vec![idx],
                    }
                }
                _ => {
                    let refs: Vec<&Element> = rects.iter().collect();
                    AlignReference::Selection(union_bounds(&refs, bounds_fn))
                }
            };
            let explicit_gap = v["explicit_gap"].as_f64();
            let actual = match op {
                "distribute_horizontal_spacing" => {
                    distribute_horizontal_spacing(&pairs, &reference, explicit_gap, bounds_fn)
                }
                "distribute_vertical_spacing" => {
                    distribute_vertical_spacing(&pairs, &reference, explicit_gap, bounds_fn)
                }
                other => panic!("{name}: unexpected op {other:?}"),
            };
            let expected = v["translations"].as_array().unwrap();
            assert_eq!(actual.len(), expected.len(), "{name}: len mismatch: {actual:?}");
            for (a, e) in actual.iter().zip(expected.iter()) {
                let ep: Vec<usize> = e["path"]
                    .as_array().unwrap()
                    .iter().map(|n| n.as_u64().unwrap() as usize).collect();
                let edx = e["dx"].as_f64().unwrap();
                let edy = e["dy"].as_f64().unwrap();
                assert_eq!(a.path, ep, "{name}: path mismatch");
                assert!((a.dx - edx).abs() < 1e-4, "{name}: dx {} != {edx}", a.dx);
                assert!((a.dy - edy).abs() < 1e-4, "{name}: dy {} != {edy}", a.dy);
            }
        }
    }
}
