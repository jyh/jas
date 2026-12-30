import Foundation

// Boolean operations on planar polygons (union, intersection,
// difference, exclusive-or). Port of jas_dioxus/src/algorithms/boolean.rs.
// See that file for the design rationale and reference papers.
//
// Data model: a `BoolPolygonSet` is a flat list of rings; a ring is a
// closed polygon expressed as a list of (x, y) vertices without the
// implicit closing vertex.
//
// THE CARRIED-RULE LAW (JYH-ratified 2026-07-26). A polygon set does
// NOT have a fill rule of its own — it carries the one its source
// declared. Rings alone are geometry, not a region: it takes a fill
// rule to say which points they enclose, and the two rules disagree on
// exactly the inter-ring cases (nested same-orientation rings are a
// hole under even-odd and a solid under non-zero; two overlapping
// same-orientation rings are a symmetric difference under even-odd and
// a union under non-zero). Neither rule is universally more natural for
// an artist — even-odd matches deliberate holes, non-zero matches
// self-crossing freehand drawing — which is why SVG and PDF put
// fill-rule ON THE PATH. jas imports and exports SVG and Path carries
// fillRule, so a rule fixed in this layer would make the boundary LIE:
// a document declaring fill-rule="nonzero" would be silently
// reinterpreted by a boolean op. Hence BoolRuledPolygonSet, which pairs
// rings with the rule that reads them, and boolCanonicalize, which
// resolves that pair into rings the rest of this file can read without
// asking. See transcripts/BOOLEAN.md, "Fill rule: the polygon set
// carries it", and the Rust twin's module docs for the full reasoning.
//
// Two corollaries, both load-bearing:
//   1. CANONICAL FORM. boolCanonicalize returns simple rings denoting
//      the same region READ UNDER EVEN-ODD, whatever rule came in — so
//      the rule is fully consumed and nothing downstream needs it. The
//      sweep takes canonical rings and emits canonical rings.
//   2. RESULTS DECLARE EVEN-ODD. Every set this file emits is declared
//      even-odd (BoolFillRule's default, and the .evenodd Path stamped
//      by Controller.applyDestructiveBoolean on multi-ring results).
//      That is deliberate for machine-made compound shapes: even-odd
//      does not depend on the sweep emitting consistent winding. A bare
//      BoolPolygonSet crossing a function boundary here therefore means
//      "even-odd, already canonical".
//
// Inputs may be self-intersecting; they are resolved as a pre-pass by
// BooleanNormalize.swift, which is where the carried rule is consumed.

// MARK: - Public types

/// A single closed ring as an array of (x, y) vertices.
public typealias BoolRing = [(Double, Double)]

/// A flat list of rings. Rings alone are geometry, not a region: which
/// points they enclose is decided by a `BoolFillRule`, which this type
/// deliberately does not fix. See the carried-rule law above.
public typealias BoolPolygonSet = [BoolRing]

/// Which fill rule reads a `BoolPolygonSet`'s rings — the thing the
/// algorithm layer must carry rather than assume. Mirrors SVG/PDF
/// `fill-rule` and the document-side `FillRule`.
public enum BoolFillRule: Equatable {
    /// SVG `fill-rule="nonzero"`. Inside iff the winding summed over
    /// ALL rings is non-zero. What a self-crossing freehand stroke
    /// means, and the SVG document default.
    case nonzero
    /// SVG `fill-rule="evenodd"`. Inside iff a ray crosses the rings an
    /// odd number of times. The DEFAULT here, because this file's own
    /// emissions are even-odd (corollary 2). That is a statement about
    /// machine-made results, never about what artwork means.
    case evenodd
}

/// The fill rule a boolean RESULT declares. Clause 4 of the
/// carried-rule law, named rather than left incidental: every emitter
/// of a multi-ring boolean result stamps THIS constant, so the choice
/// is stated in one place.
///
/// Why even-odd for machine-made compound shapes: it does not depend on
/// the sweep emitting consistent winding. A hole stays a hole even if a
/// future connection step hands its ring back wound the other way,
/// whereas a non-zero declaration would silently fill it. Artwork the
/// artist drew keeps whatever rule the artist declared — this governs
/// only what jas itself generates. Twin of Rust's RESULT_FILL_RULE.
public let boolResultFillRule: BoolFillRule = .evenodd

/// A polygon set that carries the fill rule reading it: the operand
/// type the carried-rule law calls for. Build it where the rule is
/// still known (an element's `fillRule`, an SVG attribute, a corpus
/// vector's `fill_rule`) and resolve it with `boolCanonicalize` before
/// handing rings to anything that does not take a rule.
public struct BoolRuledPolygonSet {
    public var rings: BoolPolygonSet
    public var rule: BoolFillRule

    public init(_ rings: BoolPolygonSet, rule: BoolFillRule = .evenodd) {
        self.rings = rings
        self.rule = rule
    }

    public static func evenOdd(_ rings: BoolPolygonSet) -> BoolRuledPolygonSet {
        BoolRuledPolygonSet(rings, rule: .evenodd)
    }

    public static func nonZero(_ rings: BoolPolygonSet) -> BoolRuledPolygonSet {
        BoolRuledPolygonSet(rings, rule: .nonzero)
    }

    /// This set's `boolCanonicalize`d rings.
    public var canonical: BoolPolygonSet { boolCanonicalize(self) }
}

/// Consume the carried rule: the simple rings bounding exactly the
/// region `set` denotes, read under even-odd. The ONE place a declared
/// rule is interpreted; every other function here takes canonical rings.
public func boolCanonicalize(_ set: BoolRuledPolygonSet) -> BoolPolygonSet {
    normalize(set.rings, set.rule)
}

// MARK: - Public API
//
// The four bare-BoolPolygonSet entry points read BOTH operands as
// EVEN-ODD, per the standing convention for a bare ring list. Use the
// Ruled twins whenever the operands came from a document, where the
// declared rule is known and must be honoured.

public func booleanUnion(_ a: BoolPolygonSet, _ b: BoolPolygonSet) -> BoolPolygonSet {
    runBoolean(a, b, .union)
}

public func booleanIntersect(_ a: BoolPolygonSet, _ b: BoolPolygonSet) -> BoolPolygonSet {
    runBoolean(a, b, .intersection)
}

public func booleanSubtract(_ a: BoolPolygonSet, _ b: BoolPolygonSet) -> BoolPolygonSet {
    runBoolean(a, b, .difference)
}

public func booleanExclude(_ a: BoolPolygonSet, _ b: BoolPolygonSet) -> BoolPolygonSet {
    runBoolean(a, b, .xor)
}

/// The union of many sets, `union` taking two at a time: neighbours in pairs,
/// then those unions in pairs, until one is left. A set left over at the end
/// goes on as it is. When the sets lie along a line this reads far fewer
/// points than adding them one after the other, where every step reads all of
/// the area so far.
public func unionOfNeighbours(
    _ sets: [BoolPolygonSet],
    _ union: (BoolPolygonSet, BoolPolygonSet) -> BoolPolygonSet
) -> BoolPolygonSet {
    var sets = sets
    while sets.count > 1 {
        sets = stride(from: 0, to: sets.count, by: 2).map { i in
            i + 1 < sets.count ? union(sets[i], sets[i + 1]) : sets[i]
        }
    }
    return sets.first ?? []
}

/// `a union b`, honouring each operand's declared fill rule.
public func booleanUnionRuled(_ a: BoolRuledPolygonSet,
                              _ b: BoolRuledPolygonSet) -> BoolPolygonSet {
    runBooleanRuled(a, b, .union)
}

/// `a intersect b`, honouring each operand's declared fill rule.
public func booleanIntersectRuled(_ a: BoolRuledPolygonSet,
                                  _ b: BoolRuledPolygonSet) -> BoolPolygonSet {
    runBooleanRuled(a, b, .intersection)
}

/// `a minus b`, honouring each operand's declared fill rule.
public func booleanSubtractRuled(_ a: BoolRuledPolygonSet,
                                 _ b: BoolRuledPolygonSet) -> BoolPolygonSet {
    runBooleanRuled(a, b, .difference)
}

/// `a xor b`, honouring each operand's declared fill rule.
public func booleanExcludeRuled(_ a: BoolRuledPolygonSet,
                                _ b: BoolRuledPolygonSet) -> BoolPolygonSet {
    runBooleanRuled(a, b, .xor)
}

// MARK: - Internal types

enum BoolOperation {
    case union, intersection, difference, xor
}

enum BoolPolygonId: Int {
    case subject = 0
    case clipping = 1
}

enum BoolEdgeType {
    case normal
    case sameTransition
    case differentTransition
    case nonContributing
}

/// One endpoint of an edge in the sweep-line algorithm. Two events per edge.
struct BoolSweepEvent {
    var point: (Double, Double)
    var isLeft: Bool
    var polygon: BoolPolygonId
    var otherEvent: Int
    var inOut: Bool = false
    var otherInOut: Bool = false
    var inResult: Bool = false
    var edgeType: BoolEdgeType = .normal
    var prevInResult: Int? = nil

    init(point: (Double, Double), isLeft: Bool, polygon: BoolPolygonId) {
        self.point = point
        self.isLeft = isLeft
        self.polygon = polygon
        self.otherEvent = -1
    }
}

// MARK: - Geometric primitives

func pointLexLess(_ a: (Double, Double), _ b: (Double, Double)) -> Bool {
    if a.0 != b.0 { return a.0 < b.0 }
    return a.1 < b.1
}

func boolSignedArea(_ p0: (Double, Double), _ p1: (Double, Double), _ p2: (Double, Double)) -> Double {
    (p0.0 - p2.0) * (p1.1 - p2.1) - (p1.0 - p2.0) * (p0.1 - p2.1)
}

// MARK: - Event ordering

func eventLess(_ events: [BoolSweepEvent], _ a: Int, _ b: Int) -> Bool {
    let ea = events[a]
    let eb = events[b]
    if ea.point.0 != eb.point.0 { return ea.point.0 < eb.point.0 }
    if ea.point.1 != eb.point.1 { return ea.point.1 < eb.point.1 }
    if ea.isLeft != eb.isLeft { return !ea.isLeft }  // right before left
    let otherA = events[ea.otherEvent].point
    let otherB = events[eb.otherEvent].point
    let area = boolSignedArea(ea.point, otherA, otherB)
    if area != 0.0 { return area > 0.0 }
    return ea.polygon.rawValue < eb.polygon.rawValue
}

func statusLess(_ events: [BoolSweepEvent], _ a: Int, _ b: Int) -> Bool {
    if a == b { return false }
    let ea = events[a]
    let eb = events[b]
    let otherA = events[ea.otherEvent].point
    let otherB = events[eb.otherEvent].point
    if boolSignedArea(ea.point, otherA, eb.point) != 0.0
        || boolSignedArea(ea.point, otherA, otherB) != 0.0 {
        // Not collinear
        if ea.point == eb.point {
            return boolSignedArea(ea.point, otherA, otherB) > 0.0
        }
        if eventLess(events, a, b) {
            return boolSignedArea(ea.point, otherA, eb.point) > 0.0
        }
        return boolSignedArea(eb.point, otherB, ea.point) < 0.0
    }
    // Collinear: tie-break by polygon then by point order.
    if ea.polygon != eb.polygon {
        return ea.polygon.rawValue < eb.polygon.rawValue
    }
    if ea.point != eb.point {
        return pointLexLess(ea.point, eb.point)
    }
    return pointLexLess(otherA, otherB)
}

// MARK: - Result classification

func edgeInResult(_ event: BoolSweepEvent, _ op: BoolOperation) -> Bool {
    switch event.edgeType {
    case .normal:
        switch op {
        case .union: return event.otherInOut
        case .intersection: return !event.otherInOut
        case .difference:
            return event.polygon == .subject ? event.otherInOut : !event.otherInOut
        case .xor: return true
        }
    case .sameTransition:
        return op == .union || op == .intersection
    case .differentTransition:
        return op == .difference
    case .nonContributing:
        return false
    }
}

// MARK: - Snap-rounding

let SNAP_RATIO: Double = 1e-9

/// Compute the snap-rounding grid spacing as a power of 2 fraction of
/// the combined input bounding-box diagonal. Returns nil for empty or
/// degenerate input.
func snapGrid(_ a: BoolPolygonSet, _ b: BoolPolygonSet) -> Double? {
    var minX = Double.infinity
    var minY = Double.infinity
    var maxX = -Double.infinity
    var maxY = -Double.infinity
    var any = false
    for ring in a + b {
        for (x, y) in ring {
            if x < minX { minX = x }
            if y < minY { minY = y }
            if x > maxX { maxX = x }
            if y > maxY { maxY = y }
            any = true
        }
    }
    if !any { return nil }
    let dx = maxX - minX
    let dy = maxY - minY
    let diagonal = (dx * dx + dy * dy).squareRoot()
    if diagonal <= 0.0 { return nil }
    let target = diagonal * SNAP_RATIO
    if target <= 0.0 || !target.isFinite { return nil }
    let exponent = Int(ceil(log2(target)))
    return pow(2.0, Double(exponent))
}

/// Snap each vertex to the nearest point on a power-of-2 grid lattice,
/// drop consecutive duplicates, and drop rings of fewer than 3 distinct
/// vertices.
func snapRound(_ ps: BoolPolygonSet, grid: Double) -> BoolPolygonSet {
    let snap: (Double) -> Double = { x in (x / grid).rounded() * grid }
    var out: BoolPolygonSet = []
    for ring in ps {
        var newRing: BoolRing = []
        for (x, y) in ring {
            let p = (snap(x), snap(y))
            if newRing.last.map({ $0 == p }) != true {
                newRing.append(p)
            }
        }
        while newRing.count > 1 && newRing.first! == newRing.last! {
            newRing.removeLast()
        }
        if newRing.count >= 3 {
            out.append(newRing)
        }
    }
    return out
}

func cloneNondegenerate(_ ps: BoolPolygonSet) -> BoolPolygonSet {
    ps.filter { $0.count >= 3 }
}

// MARK: - Sweep state

struct BoolSweep {
    var events: [BoolSweepEvent] = []

    mutating func addEdge(_ p1: (Double, Double), _ p2: (Double, Double), _ polygon: BoolPolygonId) {
        if p1 == p2 { return }
        let lp: (Double, Double)
        let rp: (Double, Double)
        if pointLexLess(p1, p2) {
            lp = p1; rp = p2
        } else {
            lp = p2; rp = p1
        }
        let l = events.count
        let r = l + 1
        var le = BoolSweepEvent(point: lp, isLeft: true, polygon: polygon)
        var re = BoolSweepEvent(point: rp, isLeft: false, polygon: polygon)
        le.otherEvent = r
        re.otherEvent = l
        events.append(le)
        events.append(re)
    }

    /// Add the edges that bound `ps`, read even-odd. An edge the set holds
    /// an even number of times has the same side of the region on both
    /// sides and bounds nothing: two rings that share an edge are one
    /// region across it. `ps` must be conformed, so that a shared edge is
    /// the same two vertices in every ring that has it.
    mutating func addPolygonSet(_ ps: BoolPolygonSet, _ polygon: BoolPolygonId) {
        var held: [[Double]: Int] = [:]
        var edges: [(p: (Double, Double), q: (Double, Double), times: Int)] = []
        for ring in ps where ring.count >= 3 {
            for i in ring.indices {
                let p = ring[i]
                let q = ring[(i + 1) % ring.count]
                let (l, r) = pointLexLess(p, q) ? (p, q) : (q, p)
                let key = [l.0, l.1, r.0, r.1]
                if let at = held[key] {
                    edges[at].times += 1
                } else {
                    held[key] = edges.count
                    edges.append((p, q, 1))
                }
            }
        }
        for e in edges where e.times % 2 == 1 { addEdge(e.p, e.q, polygon) }
    }
}

// MARK: - Top-level dispatch

/// How far apart, in grid steps on each axis, two points of a result ring
/// may be and still be one corner. See `dropNeighbouringPoints`.
let neighbourSteps: Double = 4.0

/// Drop every point that is within `neighbourSteps` grid steps, on both
/// axes, of the point kept before it in its ring; the wrap is judged too,
/// keeping the first point. Rings left with fewer than three points go.
///
/// Such points are one corner. Where two edges meet only up to rounding (two
/// turned shapes on one base line) the corner comes out of `conform` twice:
/// as a vertex in one cell and as the edges' crossing in a cell nearby. The
/// crossing's error grows as the corner narrows (a step at a right angle,
/// two at 30 degrees), so four steps covers corners down to about 15
/// degrees. The comparison is with the point KEPT, so a run of close points
/// thins out rather than collapsing. No point moves, and an edge moves by
/// at most four steps: under 1e-8 of the drawing's diagonal. Mirrors Rust's
/// `drop_neighbouring_points` and the reference's
/// `_drop_neighbouring_points`.
func dropNeighbouringPoints(_ ps: BoolPolygonSet, grid: Double) -> BoolPolygonSet {
    let reach = grid * neighbourSteps
    func near(_ p: (Double, Double), _ q: (Double, Double)) -> Bool {
        abs(p.0 - q.0) <= reach && abs(p.1 - q.1) <= reach
    }
    var out: BoolPolygonSet = []
    out.reserveCapacity(ps.count)
    for ring in ps {
        var kept: BoolRing = []
        kept.reserveCapacity(ring.count)
        for p in ring {
            if let q = kept.last, near(p, q) { continue }
            kept.append(p)
        }
        while kept.count >= 2, near(kept[kept.count - 1], kept[0]) {
            kept.removeLast()
        }
        if kept.count >= 3 { out.append(kept) }
    }
    return out
}

func runBoolean(_ a: BoolPolygonSet, _ b: BoolPolygonSet, _ op: BoolOperation) -> BoolPolygonSet {
    runBooleanRuled(.evenOdd(a), .evenOdd(b), op)
}

func runBooleanRuled(_ a: BoolRuledPolygonSet,
                     _ b: BoolRuledPolygonSet,
                     _ op: BoolOperation) -> BoolPolygonSet {
    // Snap-round inputs onto a grid sized as a fixed fraction of the
    // combined bounding-box diagonal. No grid means every point of both
    // operands is one point, or there is none: neither bounds a region.
    guard let grid = snapGrid(a.rings, b.rings) else { return [] }

    // Consume each operand's DECLARED fill rule (the carried-rule law):
    // resolve self-intersections and inter-ring relations into canonical
    // rings, so the sweep can keep assuming simple input rings read
    // under one rule. No-op for input that is already canonical. The
    // operand is conformed to ITSELF first: snapping bends slanted edges
    // off each other by more than the normalizer's tolerances.
    func canonical(_ set: BoolRuledPolygonSet) -> BoolPolygonSet {
        let snapped = snapRound(set.rings, grid: grid)
        return normalize(conform([snapped], spacing: grid)[0], set.rule)
    }
    let result = runBooleanSweep(canonical(a), canonical(b), grid: grid, op)
    return dropNeighbouringPoints(result, grid: grid)
}

/// Run just the Martinez sweep on inputs whose vertices are multiples of
/// `grid`. Conforms the operands to each other. Tests call this directly
/// to bypass snap-rounding and normalization.
///
/// It always ends: conformed edges meet only at shared vertices, so the
/// sweep never splits one. The events are all known before it starts, and
/// it visits each of them once.
func runBooleanSweep(
    _ a: BoolPolygonSet, _ b: BoolPolygonSet, grid: Double, _ op: BoolOperation
) -> BoolPolygonSet {
    let aEmpty = a.allSatisfy { $0.count < 3 }
    let bEmpty = b.allSatisfy { $0.count < 3 }
    if aEmpty && bEmpty { return [] }
    if aEmpty {
        switch op {
        case .union, .xor: return cloneNondegenerate(b)
        case .intersection, .difference: return []
        }
    }
    if bEmpty {
        switch op {
        case .union, .xor, .difference: return cloneNondegenerate(a)
        case .intersection: return []
        }
    }

    let both = conform([a, b], spacing: grid)
    var sweep = BoolSweep()
    sweep.addPolygonSet(both[0], .subject)
    sweep.addPolygonSet(both[1], .clipping)

    // Every event there will be, in the order the sweep visits them. No
    // two tie: conformed edges that leave one point in one direction are
    // the same edge, and an operand holds each edge once. The index is
    // the last word all the same, because Rust's sort is stable and
    // Swift's is not promised to be.
    var queue: [Int] = Array(0..<sweep.events.count)
    queue.sort { a, b in
        if eventLess(sweep.events, a, b) { return true }
        if eventLess(sweep.events, b, a) { return false }
        return a < b
    }

    var status: [Int] = []
    for idx in queue {
        if sweep.events[idx].isLeft {
            let pos = statusInsertPos(sweep.events, status, idx)
            status.insert(idx, at: pos)
            // Before the shared-edge check, which compares the in/out
            // flags of the two copies.
            computeFields(&sweep.events, status, pos)
            // An edge both operands have is two entries, side by side: the
            // subject's comes first in the queue and lies below in the
            // status line.
            if pos > 0 {
                classifySharedEdge(&sweep.events, status[pos - 1], idx, op)
            }
            sweep.events[idx].inResult = edgeInResult(sweep.events[idx], op)
        } else {
            let other = sweep.events[idx].otherEvent
            if let pos = status.firstIndex(of: other) { status.remove(at: pos) }
            sweep.events[idx].inResult = sweep.events[other].inResult
        }
    }

    return connectEdges(sweep.events, queue)
}

// MARK: - Status helpers

func statusInsertPos(_ events: [BoolSweepEvent], _ status: [Int], _ idx: Int) -> Int {
    // Linear search; status is small in practice.
    var lo = 0
    var hi = status.count
    while lo < hi {
        let mid = (lo + hi) / 2
        if statusLess(events, status[mid], idx) {
            lo = mid + 1
        } else {
            hi = mid
        }
    }
    return lo
}

// MARK: - Edges both operands have

/// If `e1` and `e2` are the same edge, one from each operand, classify the
/// pair: `e1` as nonContributing, and `e2` as sameTransition (both operands
/// lie on the same side of it) or differentTransition (on opposite sides).
/// The connection step then emits the edge once, or not at all.
///
/// This is the only way two conformed edges can overlap, so equality of the
/// end points is the whole test.
func classifySharedEdge(_ events: inout [BoolSweepEvent], _ e1: Int, _ e2: Int, _ op: BoolOperation) {
    if events[e1].polygon == events[e2].polygon { return }
    let end1 = events[events[e1].otherEvent].point
    let end2 = events[events[e2].otherEvent].point
    if events[e1].point != events[e2].point || end1 != end2 { return }
    let sameDir = events[e1].inOut == events[e2].inOut
    events[e1].edgeType = .nonContributing
    events[e2].edgeType = sameDir ? .sameTransition : .differentTransition
    events[e1].inResult = edgeInResult(events[e1], op)
    events[e2].inResult = edgeInResult(events[e2], op)
}


func computeFields(_ events: inout [BoolSweepEvent], _ status: [Int], _ pos: Int) {
    let idx = status[pos]
    if pos == 0 {
        events[idx].inOut = false
        events[idx].otherInOut = true
        return
    }
    let prev = status[pos - 1]
    let prevPolygon = events[prev].polygon
    let curPolygon = events[idx].polygon
    if curPolygon == prevPolygon {
        events[idx].inOut = !events[prev].inOut
        events[idx].otherInOut = events[prev].otherInOut
    } else {
        let prevVertical = events[prev].point.0 == events[events[prev].otherEvent].point.0
        events[idx].inOut = !events[prev].otherInOut
        events[idx].otherInOut = prevVertical ? !events[prev].inOut : events[prev].inOut
    }
    if events[prev].inResult {
        events[idx].prevInResult = prev
    } else {
        events[idx].prevInResult = events[prev].prevInResult
    }
}

// MARK: - Connection step

func connectEdges(_ events: [BoolSweepEvent], _ order: [Int]) -> BoolPolygonSet {
    var inResultList: [Int] = []
    for idx in order {
        let e = events[idx]
        let isIn = e.isLeft ? e.inResult : events[e.otherEvent].inResult
        if isIn {
            inResultList.append(idx)
        }
    }

    var posInResult: [Int: Int] = [:]
    posInResult.reserveCapacity(inResultList.count)
    for (i, idx) in inResultList.enumerated() {
        posInResult[idx] = i
    }

    var visited = [Bool](repeating: false, count: inResultList.count)
    var result: BoolPolygonSet = []

    for start in 0..<inResultList.count {
        if visited[start] { continue }
        var ring: BoolRing = []
        var i = start
        while true {
            visited[i] = true
            let curEvent = inResultList[i]
            ring.append(events[curEvent].point)
            let partner = events[curEvent].otherEvent
            guard let partnerPos = posInResult[partner] else { break }
            visited[partnerPos] = true
            let partnerPoint = events[partner].point
            var next: Int? = nil
            var j = partnerPos + 1
            while j < inResultList.count {
                if !visited[j] {
                    if events[inResultList[j]].point == partnerPoint {
                        next = j; break
                    }
                    if events[inResultList[j]].point.0 > partnerPoint.0 { break }
                }
                j += 1
            }
            if next == nil {
                var k = partnerPos
                while k > 0 {
                    k -= 1
                    if !visited[k] {
                        if events[inResultList[k]].point == partnerPoint {
                            next = k; break
                        }
                        if events[inResultList[k]].point.0 < partnerPoint.0 { break }
                    }
                }
            }
            guard let n = next else { break }
            i = n
            if i == start { break }
        }
        if ring.count >= 3 {
            result.append(ring)
        }
    }

    // Split any ring that revisits a vertex. See splitPinchedRings: the
    // walk above cannot tell which of two regions touching at a pinch
    // vertex it is on, so it produces one self-touching ring where the
    // answer is two simple ones.
    return splitPinchedRings(result)
}

/// Cut every ring that visits the same vertex twice into the separate
/// loops it really is. Port of Rust `split_pinched_rings`.
///
/// WHY THE SWEEP NEEDS THIS. connectEdges walks the result boundary
/// edge by edge, and at a vertex where two output regions touch at a
/// single point it cannot tell which region it is on: both regions'
/// edges are incident to that one vertex. So it walks into one lobe,
/// back out through the pinch, and on into the other, returning ONE
/// ring that visits the pinch twice. The region is right - area and
/// every sample point are correct - but the ring is not simple, and
/// EVERY BoolPolygonSet consumer assumes simple rings (the normalizer's
/// fast path, the even-odd renderer, the refit). EXCLUDE of two squares
/// overlapping at a corner is the canonical case: twelve vertices
/// visiting (10,5) and (5,10) twice, where the answer is two L-shapes
/// of 75 touching only at those two isolated points.
///
/// WHY IT IS EXACT. Cutting at the repeat is region-preserving by
/// construction. If a ring reads `... a, X, b ... c, X, d ...` then the
/// span from the first X up to (not including) the second is a closed
/// loop on its own - it starts and ends at X - and the remainder, with
/// the duplicate X kept once, is another. No vertex is invented, none
/// is moved, and the two loops' signed areas sum to the original's.
/// The recursion handles a ring with several pinches (EXCLUDE has two).
///
/// Order is fixed - lobe before remainder, first repeat by (j, i) - so
/// Rust and Swift emit the same rings in the same sequence, which the
/// exact-comparison corpus requires.
///
/// COST. firstRepeatedVertex is O(n) expected on a ring of at least
/// `pinchMapThreshold` vertices and O(n^2) worst case below it, and each
/// cut removes one duplicate vertex, so a ring with p pinches costs
/// O(p * n) expected for a long ring and at most O(p * threshold^2) for a
/// short one - the latter bounded by 8001 comparisons per call (the n=127
/// worst case; see `pinchMapThreshold`), measured at 2.23 us. The
/// pathological limit is O(n^2) either way, where a
/// constant fraction of vertices is a pinch. The overwhelmingly common
/// p = 0 (one pass, no split) and the EXCLUDE-corner p = 2 are linear on
/// long rings. Worth stating because this runs on EVERY boolean result,
/// including curve-flattened ones with thousands of vertices; the same
/// bound is documented on the normalizer's O(E^2) arrangement.
func splitPinchedRings(_ rings: BoolPolygonSet) -> BoolPolygonSet {
    var out: BoolPolygonSet = []
    for ring in rings {
        splitPinchedRing(ring, &out)
    }
    return out
}

private func splitPinchedRing(_ ring: BoolRing, _ out: inout BoolPolygonSet) {
    if ring.count < 3 { return }
    guard let (i, j) = firstRepeatedVertex(ring) else {
        out.append(ring)
        return
    }
    // ring[i] == ring[j], i < j.
    let lobe: BoolRing = Array(ring[i..<j])
    var rest: BoolRing = Array(ring[0..<i])
    rest.append(contentsOf: ring[j...])
    splitPinchedRing(lobe, &out)
    splitPinchedRing(rest, &out)
}

/// The hash key of a vertex. Nil-able at the call site: a NaN
/// coordinate has no key, because it can never equal anything.
///
/// The key must reproduce Double == EXACTLY, and a raw bitPattern does
/// not:
///
///  * -0.0 == 0.0 is true while the bit patterns differ, so a raw key
///    would MISS a pinch. `x + 0.0` maps -0.0 to +0.0 and is the
///    identity on every other value (no rounding), which fixes it.
///  * NaN != NaN, yet two NaNs of the same payload have equal bits, so
///    a raw key would INVENT a pinch. Keeping a NaN-bearing vertex out
///    of the map entirely makes it match nothing - exactly what == does.
///
/// firstRepeatedVertexMatchesTheQuadraticScan pins both cases against
/// the pairwise scan.
struct BoolVertexKey: Hashable {
    let x: UInt64
    let y: UInt64

    init?(_ v: (Double, Double)) {
        if v.0.isNaN || v.1.isNaN { return nil }
        x = (v.0 + 0.0).bitPattern
        y = (v.1 + 0.0).bitPattern
    }
}

/// Ring length at which firstRepeatedVertex switches from the pairwise
/// scan to the index map.
///
/// MEASURED, not assumed, and the measurement is CHECKABLE: the harness
/// lives at scripts/benchmarks/pinch_dispatcher/ (PinchBench.swift and
/// pinch_bench.rs), standalone and outside every build, so a reader can
/// re-derive this table rather than trust it. Method: the two bodies over
/// pinch-free rings (the case both must scan to the end), `swiftc -O` and
/// `rustc -O` on an Apple-silicon laptop, iteration counts calibrated per
/// case to at least 100 ms of work, best-of-5 timed repeats, and an opaque
/// barrier on BOTH the argument and the result. Swift has no
/// `std::hint::black_box`, so the harness feeds the result into a global
/// accumulator and passes the ring through an `@inline(never)` identity.
/// Both halves of that barrier are load-bearing: without them `swiftc -O`
/// deletes the timed loop outright and the scan appears to cost 0.0 ns at
/// every n.
///
///     n     | Swift scan | Swift map | Rust scan | Rust map
///     ------|------------|-----------|-----------|---------
///     4     | 9.3 ns     | 183 ns    | 3.6 ns    | 77 ns
///     64    | 0.56 us    | 2.20 us   | 0.58 us   | 1.12 us
///     127   | 2.23 us    | 4.21 us   | 2.55 us   | 2.41 us
///     128   | 2.27 us    | 4.25 us   | 2.48 us   | 2.32 us
///     256   | 9.05 us    | 8.36 us   | 9.15 us   | 4.58 us
///     4096  | 1886 us    | 139 us    | 1897 us   | 71.7 us
///
/// The n=4 row carries a caveat two earlier versions of this table did
/// not. The scan at n=4 performs three comparisons, which costs at or
/// below the harness floor: an empty-bodied call through the same barriers
/// measures 7.7-8.8 ns in Swift and 0.6-0.7 ns in Rust, so nearly all of
/// the Swift 9.3 ns and about a fifth of the Rust 3.6 ns is harness rather
/// than algorithm. The RATIO at n=4 is therefore not a reproducible
/// quantity. This harness reads 20-21x in both languages; an earlier
/// version of this doc asserted 77x and 28x; a third, independent harness
/// read 10.5x in Rust. Do not cite a ratio here. What all of them agree on
/// is the figure that is actually load-bearing: the map's ABSOLUTE cost on
/// a short ring, 183-196 ns in Swift and 73-84 ns in Rust across every run
/// any of the three harnesses has recorded. That fixed cost - not any
/// ratio - is what the map-only version this replaces paid on every short
/// ring, and it is the whole reason the dispatcher exists.
///
/// The remaining rows do reproduce, within about 10% run to run. The map
/// overtakes the scan near n=230 in Swift and near n=125 in Rust, and by
/// n=4096 it is 14x faster in Swift and 26-27x in Rust.
///
/// Which rings are short, computed rather than assumed. Rect and Polygon
/// operands contribute a handful of vertices. An Ellipse is flattened by
/// ellipseToRing to ceil(pi * sqrt(r / 2p)) vertices (min 8) for major
/// radius r at the boolean precision, whose default is 0.0283 - so 30
/// vertices at r=5, 42 at r=10, 94 at r=50, 133 at r=100, 296 at r=500.
/// Ellipse-driven results are therefore NOT all short: the n=128 boundary
/// falls at r ~ 94 pt, which is ordinary artwork. (An earlier draft of
/// this doc asserted they all sat far below the crossover. They do not.)
///
/// That is what makes 128 a good shared constant rather than merely a
/// legible one: it puts small shapes and rect/polygon work on the scan and
/// large ellipse results on the map, each on the side where it wins. It
/// sits AT Rust's crossover rather than comfortably above it: five repeats
/// of the search for the smallest n at which the map first wins returned
/// 120, 120, 120, 124 and 132, and at n=127/128 the two bodies are within
/// 10% of each other, so the choice costs little in either direction right
/// at the boundary. (Swift's four repeats returned 224, 228, 228, 232.)
/// The most Swift can lose by switching at 128 instead of its own ~230 is
/// the n=128 row: 4.25 us against 2.27 us, about 2 us. In the other
/// direction the scan's worst case below the threshold is the longest ring
/// it is ever handed, n=127, at 126*127/2 = 8001 comparisons, measured at
/// 2.23 us in Swift and 2.55 us in Rust. (An earlier version of this line
/// wrote 127*128/2 = 8128. That is the count for n=128 - a length this
/// threshold routes to the map, not to the scan.) Both bounds are small
/// and explicit.
///
/// The threshold cannot change WHAT is returned: both bodies return the
/// same pair for every ring, which
/// firstRepeatedVertexMatchesTheQuadraticScan checks directly on each of
/// them, and firstRepeatedVertexAgreesAcrossTheThreshold checks on rings
/// straddling this value.
let pinchMapThreshold = 128

/// The first repeated vertex of `ring` as (i, j) with i < j and
/// ring[i] == ring[j], scanning j ascending then i ascending so the
/// choice is total and port-independent. Exact equality is the right
/// test: the sweep's vertices come from snap-rounded input and
/// arrangement splits, so a revisited vertex is bit-identical.
///
/// COST. O(n^2) worst case below `pinchMapThreshold` and O(n) expected at
/// or above it - see that constant for the measurements behind the
/// switch. The post-pass runs on EVERY boolean result, so both regimes
/// matter: ordinary results are short and the scan wins there, while a
/// curve-flattened result carries thousands of vertices, where the scan
/// costs milliseconds.
///
/// Both bodies return the SAME pair. The map holds the FIRST index at
/// which each distinct vertex was seen (insert only when absent) and j
/// still ascends, so it reports the same (smallest j that repeats,
/// smallest i equal to it) the scan does. That identity is load-bearing:
/// splitPinchedRing cuts at this pair, and the exact-comparison corpus
/// pins the resulting ring order across both ports. jas_dioxus carries
/// the identical pair of bodies, threshold and key canonicalization
/// included.
///
/// Internal (not private) only so the differential test can drive it.
func firstRepeatedVertex(_ ring: BoolRing) -> (Int, Int)? {
    ring.count < pinchMapThreshold
        ? firstRepeatedVertexScan(ring)
        : firstRepeatedVertexMap(ring)
}

/// The pairwise scan. Separately named so the differential test can drive
/// it on rings of any length, not only the ones the threshold routes here.
func firstRepeatedVertexScan(_ ring: BoolRing) -> (Int, Int)? {
    guard ring.count > 1 else { return nil }
    for j in 1..<ring.count {
        for i in 0..<j {
            if ring[i] == ring[j] { return (i, j) }
        }
    }
    return nil
}

/// The index-map reduction. Separately named for the same reason as
/// firstRepeatedVertexScan.
func firstRepeatedVertexMap(_ ring: BoolRing) -> (Int, Int)? {
    var seen: [BoolVertexKey: Int] = [:]
    seen.reserveCapacity(ring.count)
    for (j, v) in ring.enumerated() {
        guard let key = BoolVertexKey(v) else { continue }
        if let i = seen[key] { return (i, j) }
        seen[key] = j
    }
    return nil
}
