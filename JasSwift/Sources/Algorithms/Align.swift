/// Align and distribute operations — Swift port of
/// `jas_dioxus/src/algorithms/align.rs`. See
/// `transcripts/ALIGN.md` for the spec.
///
/// This module owns the geometry of the 14 Align panel buttons.
/// Each operation reads a list of (path, Element) pairs plus an
/// `AlignReference` (selection bbox, artboard rectangle, or
/// designated key object) and returns an array of `AlignTranslation`
/// values for the caller to apply.
///
/// Callers are responsible for taking a document snapshot, pre-
/// pending each element's transform with the returned (dx, dy),
/// and committing the transaction.

import Foundation

/// Fixed reference a single Align / Distribute / Distribute
/// Spacing operation consults.
public enum AlignReference: Equatable {
    case selection(BBox)
    case artboard(BBox)
    case keyObject(bbox: BBox, path: ElementPath)

    public var bbox: BBox {
        switch self {
        case .selection(let b): return b
        case .artboard(let b): return b
        case .keyObject(let b, _): return b
        }
    }

    public var keyPath: ElementPath? {
        if case .keyObject(_, let p) = self { return p }
        return nil
    }

    public static func == (lhs: AlignReference, rhs: AlignReference) -> Bool {
        switch (lhs, rhs) {
        case (.selection(let a), .selection(let b)):
            return a.x == b.x && a.y == b.y && a.width == b.width && a.height == b.height
        case (.artboard(let a), .artboard(let b)):
            return a.x == b.x && a.y == b.y && a.width == b.width && a.height == b.height
        case (.keyObject(let ab, let ap), .keyObject(let bb, let bp)):
            return ab.x == bb.x && ab.y == bb.y && ab.width == bb.width && ab.height == bb.height
                && ap == bp
        default:
            return false
        }
    }
}

/// Per-element translation emitted by an Align operation.
public struct AlignTranslation {
    public let path: ElementPath
    public let dx: Double
    public let dy: Double

    public init(path: ElementPath, dx: Double, dy: Double) {
        self.path = path
        self.dx = dx
        self.dy = dy
    }
}

extension AlignTranslation: Equatable {
    public static func == (lhs: AlignTranslation, rhs: AlignTranslation) -> Bool {
        lhs.path == rhs.path && lhs.dx == rhs.dx && lhs.dy == rhs.dy
    }
}

/// Bounds-lookup function. Pass `alignPreviewBounds` when Use
/// Preview Bounds is checked in the panel menu; otherwise pass
/// `alignGeometricBounds`. See ALIGN.md §Bounding box selection.
public typealias AlignBoundsFn = (Element) -> BBox

public func alignPreviewBounds(_ e: Element) -> BBox { e.bounds }
public func alignGeometricBounds(_ e: Element) -> BBox { e.geometricBounds }

/// Resolver-aware [`AlignBoundsFn`] body (RESOLVEDALIGN): the resolved box for
/// the three kinds whose geometry lives behind an id — a symbol instance, a
/// recorded and a generated element — `leaf` for everything else, and for a
/// container the union over members under the same rule.
///
/// BOTH modes needed it: `alignPreviewBounds` and `alignGeometricBounds` are
/// each resolver-less, so an instance measured as a zero box at the origin
/// whichever way Use Preview Bounds was set. Measured in the Rust twin: an
/// instance whose true right edge was 15 aligned as though it were 0, so Align
/// Right moved it 110 instead of 95.
///
/// `leaf` is a PARAMETER rather than hard-coded to the geometric box, because
/// hard-coding it would fix the instance and silently drop stroke inflation
/// from every stroked element inside a group.
///
/// An element that occupies nothing (a dangling instance) yields the degenerate
/// box at the origin — exactly what it yielded before. That case is
/// deliberately unchanged; only the RESOLVABLE case moves.
///
/// Mirrors Rust `align::resolved_bounds` (algorithms/align.rs).
public func alignResolvedBounds(_ e: Element,
                                _ resolver: ElementResolver,
                                _ leaf: (Element) -> BBox) -> BBox {
    resolvedBoundsWith(e, resolver, leaf) ?? (x: 0, y: 0, width: 0, height: 0)
}

/// Union the bounding boxes of an element list using the given
/// bounds function. Returns `(0, 0, 0, 0)` when the list is empty.
public func alignUnionBounds(_ elements: [Element], _ boundsFn: AlignBoundsFn) -> BBox {
    guard !elements.isEmpty else { return (0, 0, 0, 0) }
    var minX = Double.infinity, minY = Double.infinity
    var maxX = -Double.infinity, maxY = -Double.infinity
    for e in elements {
        let b = boundsFn(e)
        minX = min(minX, b.x); minY = min(minY, b.y)
        maxX = max(maxX, b.x + b.width); maxY = max(maxY, b.y + b.height)
    }
    return (minX, minY, maxX - minX, maxY - minY)
}

/// Axis of an operation — horizontal ops move in x; vertical in y.
public enum AlignAxis {
    case horizontal, vertical
}

/// Which edge or midpoint along the axis the operation anchors to.
public enum AlignAxisAnchor {
    case min, center, max
}

/// Extract (min, max, center) along the given axis from a bbox.
public func alignAxisExtent(_ bbox: BBox, _ axis: AlignAxis) -> (Double, Double, Double) {
    switch axis {
    case .horizontal: return (bbox.x, bbox.x + bbox.width, bbox.x + bbox.width / 2.0)
    case .vertical: return (bbox.y, bbox.y + bbox.height, bbox.y + bbox.height / 2.0)
    }
}

/// The anchor position of a bbox along a given axis.
public func alignAnchorPosition(
    _ bbox: BBox, _ axis: AlignAxis, _ anchor: AlignAxisAnchor
) -> Double {
    let (lo, hi, mid) = alignAxisExtent(bbox, axis)
    switch anchor {
    case .min: return lo
    case .center: return mid
    case .max: return hi
    }
}

/// Generic alignment driver used by the six public Align
/// operations. For each selected element whose bbox anchor differs
/// from the reference bbox anchor along the given axis, emit a
/// translation that moves it onto the target.
///
/// Elements whose path matches `reference.keyPath` are skipped —
/// the key object never moves, per ALIGN.md §Align To target.
/// Zero-delta translations are omitted per the identity-value
/// rule in ALIGN.md §SVG attribute mapping.
public func alignAlongAxis(
    _ elements: [(ElementPath, Element)],
    _ reference: AlignReference,
    _ axis: AlignAxis,
    _ anchor: AlignAxisAnchor,
    _ boundsFn: AlignBoundsFn
) -> [AlignTranslation] {
    let target = alignAnchorPosition(reference.bbox, axis, anchor)
    let keyPath = reference.keyPath
    var out: [AlignTranslation] = []
    for (path, elem) in elements {
        if path == keyPath { continue }
        let pos = alignAnchorPosition(boundsFn(elem), axis, anchor)
        let delta = target - pos
        if delta == 0 { continue }
        let (dx, dy): (Double, Double) = switch axis {
        case .horizontal: (delta, 0)
        case .vertical: (0, delta)
        }
        out.append(AlignTranslation(path: path, dx: dx, dy: dy))
    }
    return out
}

/// ALIGN_LEFT_BUTTON. Move every non-key element so its left edge
/// coincides with the reference's left edge.
public func alignLeft(
    _ elements: [(ElementPath, Element)],
    _ reference: AlignReference,
    _ boundsFn: AlignBoundsFn
) -> [AlignTranslation] {
    alignAlongAxis(elements, reference, .horizontal, .min, boundsFn)
}

/// ALIGN_HORIZONTAL_CENTER_BUTTON. Move every non-key element so
/// its horizontal center coincides with the reference's.
public func alignHorizontalCenter(
    _ elements: [(ElementPath, Element)],
    _ reference: AlignReference,
    _ boundsFn: AlignBoundsFn
) -> [AlignTranslation] {
    alignAlongAxis(elements, reference, .horizontal, .center, boundsFn)
}

/// ALIGN_RIGHT_BUTTON. Move every non-key element so its right
/// edge coincides with the reference's right edge.
public func alignRight(
    _ elements: [(ElementPath, Element)],
    _ reference: AlignReference,
    _ boundsFn: AlignBoundsFn
) -> [AlignTranslation] {
    alignAlongAxis(elements, reference, .horizontal, .max, boundsFn)
}

/// ALIGN_TOP_BUTTON. Move every non-key element so its top edge
/// coincides with the reference's top edge.
public func alignTop(
    _ elements: [(ElementPath, Element)],
    _ reference: AlignReference,
    _ boundsFn: AlignBoundsFn
) -> [AlignTranslation] {
    alignAlongAxis(elements, reference, .vertical, .min, boundsFn)
}

/// ALIGN_VERTICAL_CENTER_BUTTON. Move every non-key element so
/// its vertical center coincides with the reference's.
public func alignVerticalCenter(
    _ elements: [(ElementPath, Element)],
    _ reference: AlignReference,
    _ boundsFn: AlignBoundsFn
) -> [AlignTranslation] {
    alignAlongAxis(elements, reference, .vertical, .center, boundsFn)
}

/// ALIGN_BOTTOM_BUTTON. Move every non-key element so its bottom
/// edge coincides with the reference's bottom edge.
public func alignBottom(
    _ elements: [(ElementPath, Element)],
    _ reference: AlignReference,
    _ boundsFn: AlignBoundsFn
) -> [AlignTranslation] {
    alignAlongAxis(elements, reference, .vertical, .max, boundsFn)
}

/// Generic driver for the six Distribute operations. Sorts the
/// selection by current anchor position along the axis, determines
/// the span from the reference (extremal anchors for Selection or
/// KeyObject, artboard extent for Artboard), and emits translations
/// that place each element's anchor at an evenly-spaced position
/// within the span.
///
/// Distribute operations require at least 3 elements per ALIGN.md
/// §Enable and disable rules; fewer yields an empty output. Key
/// objects are skipped; zero-delta translations are omitted.
public func distributeAlongAxis(
    _ elements: [(ElementPath, Element)],
    _ reference: AlignReference,
    _ axis: AlignAxis,
    _ anchor: AlignAxisAnchor,
    _ boundsFn: AlignBoundsFn
) -> [AlignTranslation] {
    let n = elements.count
    if n < 3 { return [] }
    // (original_index, current_anchor).
    var indexed: [(Int, Double)] = elements.enumerated().map { (i, pair) in
        (i, alignAnchorPosition(boundsFn(pair.1), axis, anchor))
    }
    // Tie-break on original index: Swift's sort is not guaranteed stable, so
    // ties must keep original element order to match Python list.sort / Rust
    // sort_by (Array.stable_sort in OCaml) — otherwise distribute diverges.
    indexed.sort { $0.1 != $1.1 ? $0.1 < $1.1 : $0.0 < $1.0 }

    let (minAnchor, maxAnchor): (Double, Double) = switch reference {
    case .selection, .keyObject:
        (indexed.first!.1, indexed.last!.1)
    case .artboard(let bbox):
        { let (lo, hi, _) = alignAxisExtent(bbox, axis); return (lo, hi) }()
    }

    let keyPath = reference.keyPath
    var out: [AlignTranslation] = []
    for (sortedIdx, (originalIdx, current)) in indexed.enumerated() {
        let t = Double(sortedIdx) / Double(n - 1)
        let newAnchor = minAnchor + (maxAnchor - minAnchor) * t
        let delta = newAnchor - current
        if delta == 0 { continue }
        let (path, _) = elements[originalIdx]
        if path == keyPath { continue }
        let (dx, dy): (Double, Double) = switch axis {
        case .horizontal: (delta, 0)
        case .vertical: (0, delta)
        }
        out.append(AlignTranslation(path: path, dx: dx, dy: dy))
    }
    // Emit in path order for deterministic output.
    out.sort { $0.path.lexicographicallyPrecedes($1.path) }
    return out
}

/// DISTRIBUTE_LEFT_BUTTON. Redistribute left-edge anchors evenly.
public func distributeLeft(
    _ elements: [(ElementPath, Element)],
    _ reference: AlignReference,
    _ boundsFn: AlignBoundsFn
) -> [AlignTranslation] {
    distributeAlongAxis(elements, reference, .horizontal, .min, boundsFn)
}

/// DISTRIBUTE_HORIZONTAL_CENTER_BUTTON.
public func distributeHorizontalCenter(
    _ elements: [(ElementPath, Element)],
    _ reference: AlignReference,
    _ boundsFn: AlignBoundsFn
) -> [AlignTranslation] {
    distributeAlongAxis(elements, reference, .horizontal, .center, boundsFn)
}

/// DISTRIBUTE_RIGHT_BUTTON.
public func distributeRight(
    _ elements: [(ElementPath, Element)],
    _ reference: AlignReference,
    _ boundsFn: AlignBoundsFn
) -> [AlignTranslation] {
    distributeAlongAxis(elements, reference, .horizontal, .max, boundsFn)
}

/// DISTRIBUTE_TOP_BUTTON.
public func distributeTop(
    _ elements: [(ElementPath, Element)],
    _ reference: AlignReference,
    _ boundsFn: AlignBoundsFn
) -> [AlignTranslation] {
    distributeAlongAxis(elements, reference, .vertical, .min, boundsFn)
}

/// DISTRIBUTE_VERTICAL_CENTER_BUTTON.
public func distributeVerticalCenter(
    _ elements: [(ElementPath, Element)],
    _ reference: AlignReference,
    _ boundsFn: AlignBoundsFn
) -> [AlignTranslation] {
    distributeAlongAxis(elements, reference, .vertical, .center, boundsFn)
}

/// DISTRIBUTE_BOTTOM_BUTTON.
public func distributeBottom(
    _ elements: [(ElementPath, Element)],
    _ reference: AlignReference,
    _ boundsFn: AlignBoundsFn
) -> [AlignTranslation] {
    distributeAlongAxis(elements, reference, .vertical, .max, boundsFn)
}

/// Generic driver for the two Distribute Spacing operations.
/// Sorts the selection along the axis by min-edge and equalises
/// the gaps between consecutive bboxes. Behaviour depends on
/// `explicitGap`:
///
/// - `nil` (average mode): first and last elements hold; interior
///   gaps average to (span − Σ sizes) / (n − 1).
/// - `.some(gap)` (explicit mode): the key object holds; others
///   walk outward with exactly `gap` points of space between
///   consecutive bboxes. Requires a key-object reference —
///   returns empty otherwise.
///
/// Fewer than 3 elements yield an empty output. Key objects are
/// skipped; zero-delta translations are omitted.
public func distributeSpacingAlongAxis(
    _ elements: [(ElementPath, Element)],
    _ reference: AlignReference,
    _ axis: AlignAxis,
    _ explicitGap: Double?,
    _ boundsFn: AlignBoundsFn
) -> [AlignTranslation] {
    let n = elements.count
    if n < 3 { return [] }
    // (original_idx, lo, hi) along the axis.
    var sorted: [(Int, Double, Double)] = elements.enumerated().map { (i, pair) in
        let (lo, hi, _) = alignAxisExtent(boundsFn(pair.1), axis)
        return (i, lo, hi)
    }
    // Stable tie-break on original index (see distribute-anchor above).
    sorted.sort { $0.1 != $1.1 ? $0.1 < $1.1 : $0.0 < $1.0 }
    if explicitGap == nil {
        // The two that hold: the one that begins first, and of the others the one that ends last.
        var end = 1
        for k in 2..<n {
            if sorted[k].2 >= sorted[end].2 {
                end = k
            }
        }
        let last = sorted.remove(at: end)
        sorted.append(last)
    }

    let newMins: [Double]
    if let gap = explicitGap {
        guard let keyPath = reference.keyPath,
              let keyOriginalIdx = elements.firstIndex(where: { $0.0 == keyPath }),
              let keySortedIdx = sorted.firstIndex(where: { $0.0 == keyOriginalIdx })
        else { return [] }
        var positions: [Double] = Array(repeating: 0, count: n)
        positions[keySortedIdx] = sorted[keySortedIdx].1
        // Walk forward.
        if keySortedIdx + 1 < n {
            for i in (keySortedIdx + 1)..<n {
                let prevSize = sorted[i - 1].2 - sorted[i - 1].1
                positions[i] = positions[i - 1] + prevSize + gap
            }
        }
        // Walk backward.
        if keySortedIdx > 0 {
            for i in stride(from: keySortedIdx - 1, through: 0, by: -1) {
                let size = sorted[i].2 - sorted[i].1
                positions[i] = positions[i + 1] - gap - size
            }
        }
        newMins = positions
    } else {
        let totalSpan = sorted[n - 1].2 - sorted[0].1
        let totalSizes = sorted.reduce(0.0) { $0 + ($1.2 - $1.1) }
        let gap = (totalSpan - totalSizes) / Double(n - 1)
        var positions: [Double] = []
        positions.reserveCapacity(n)
        var cursor = sorted[0].1
        for entry in sorted {
            positions.append(cursor)
            cursor += (entry.2 - entry.1) + gap
        }
        newMins = positions
    }

    let keyPath = reference.keyPath
    var out: [AlignTranslation] = []
    for (sortedIdx, entry) in sorted.enumerated() {
        let (originalIdx, oldMin, _) = entry
        let delta = newMins[sortedIdx] - oldMin
        if delta == 0 { continue }
        let (path, _) = elements[originalIdx]
        if path == keyPath { continue }
        let (dx, dy): (Double, Double) = switch axis {
        case .horizontal: (delta, 0)
        case .vertical: (0, delta)
        }
        out.append(AlignTranslation(path: path, dx: dx, dy: dy))
    }
    out.sort { $0.path.lexicographicallyPrecedes($1.path) }
    return out
}

/// DISTRIBUTE_VERTICAL_SPACING_BUTTON. Equalise vertical gaps.
public func distributeVerticalSpacing(
    _ elements: [(ElementPath, Element)],
    _ reference: AlignReference,
    _ explicitGap: Double?,
    _ boundsFn: AlignBoundsFn
) -> [AlignTranslation] {
    distributeSpacingAlongAxis(elements, reference, .vertical, explicitGap, boundsFn)
}

/// DISTRIBUTE_HORIZONTAL_SPACING_BUTTON. Equalise horizontal gaps.
public func distributeHorizontalSpacing(
    _ elements: [(ElementPath, Element)],
    _ reference: AlignReference,
    _ explicitGap: Double?,
    _ boundsFn: AlignBoundsFn
) -> [AlignTranslation] {
    distributeSpacingAlongAxis(elements, reference, .horizontal, explicitGap, boundsFn)
}
