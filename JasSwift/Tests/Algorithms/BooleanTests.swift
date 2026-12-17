import Foundation
import Testing
@testable import JasLib

// Mirrors the boolean ops test suite in
// jas_dioxus/src/algorithms/boolean.rs and the normalizer tests in
// jas_dioxus/src/algorithms/normalize.rs.
//
// We assert on regions, never on raw vertex sequences. The
// implementation is free to choose any vertex ordering, ring count,
// or orientation as long as the resulting region matches.

// MARK: - Region helpers

private let EPS: Double = 1e-9

// The three region metrics live in one place,
// Sources/Algorithms/PolygonMetrics.swift, and are gated by the
// `polygon_metrics` corpus family. This file used to carry a private
// copy and ToolsAlgorithm/AlgorithmRoundtrip.swift a second one, with
// nothing comparing them.
private let ringSignedAreaT = ringSignedArea
private let polygonSetAreaT = polygonSetArea
private let pointInPolygonSetT = pointInPolygonSet

private func polygonSetBboxT(_ ps: BoolPolygonSet) -> (Double, Double, Double, Double)? {
    var minX = Double.infinity, minY = Double.infinity
    var maxX = -Double.infinity, maxY = -Double.infinity
    var any = false
    for ring in ps {
        for (x, y) in ring {
            if x < minX { minX = x }
            if y < minY { minY = y }
            if x > maxX { maxX = x }
            if y > maxY { maxY = y }
            any = true
        }
    }
    return any ? (minX, minY, maxX - minX, maxY - minY) : nil
}

private func approxEqT(_ a: Double, _ b: Double) -> Bool {
    abs(a - b) < EPS
}

private func assertRegion(
    _ actual: BoolPolygonSet,
    expectedArea: Double,
    insidePts: [(Double, Double)] = [],
    outsidePts: [(Double, Double)] = [],
    expectedBbox: (Double, Double, Double, Double)? = nil
) {
    let area = polygonSetAreaT(actual)
    #expect(approxEqT(area, expectedArea), "area mismatch: expected \(expectedArea) got \(area), rings: \(actual)")
    for pt in insidePts {
        #expect(pointInPolygonSetT(actual, pt), "point \(pt) should be inside \(actual)")
    }
    for pt in outsidePts {
        #expect(!pointInPolygonSetT(actual, pt), "point \(pt) should be outside \(actual)")
    }
    if let exp = expectedBbox, expectedArea > EPS {
        let act = polygonSetBboxT(actual)!
        #expect(approxEqT(act.0, exp.0) && approxEqT(act.1, exp.1)
                && approxEqT(act.2, exp.2) && approxEqT(act.3, exp.3),
                "bbox mismatch: expected \(exp), got \(act)")
    }
}

private func assertEmpty(_ actual: BoolPolygonSet) {
    let area = actual.map { abs(ringSignedAreaT($0)) }.reduce(0.0, +)
    #expect(area < EPS, "expected empty region, got area \(area), rings: \(actual)")
}

// MARK: - Fixtures

private func squareA() -> BoolPolygonSet {
    [[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]]
}
private func squareBOverlap() -> BoolPolygonSet {
    [[(5.0, 5.0), (15.0, 5.0), (15.0, 15.0), (5.0, 15.0)]]
}
private func squareDisjoint() -> BoolPolygonSet {
    [[(20.0, 0.0), (30.0, 0.0), (30.0, 10.0), (20.0, 10.0)]]
}
private func squareInside() -> BoolPolygonSet {
    [[(3.0, 3.0), (7.0, 3.0), (7.0, 7.0), (3.0, 7.0)]]
}
private func squareEdgeTouching() -> BoolPolygonSet {
    [[(10.0, 0.0), (20.0, 0.0), (20.0, 10.0), (10.0, 10.0)]]
}
private func squareVertexTouching() -> BoolPolygonSet {
    [[(10.0, 10.0), (20.0, 10.0), (20.0, 20.0), (10.0, 20.0)]]
}

// MARK: - Trivial cases

@Test func boolUnionDisjoint() {
    let result = booleanUnion(squareA(), squareDisjoint())
    assertRegion(result, expectedArea: 200.0,
                 insidePts: [(5, 5), (25, 5)], outsidePts: [(15, 5), (-1, -1)])
}

@Test func boolIntersectDisjointEmpty() {
    assertEmpty(booleanIntersect(squareA(), squareDisjoint()))
}

@Test func boolSubtractDisjoint() {
    let result = booleanSubtract(squareA(), squareDisjoint())
    assertRegion(result, expectedArea: 100.0,
                 insidePts: [(5, 5)], outsidePts: [(25, 5)],
                 expectedBbox: (0, 0, 10, 10))
}

@Test func boolExcludeDisjoint() {
    let result = booleanExclude(squareA(), squareDisjoint())
    assertRegion(result, expectedArea: 200.0,
                 insidePts: [(5, 5), (25, 5)], outsidePts: [(15, 5)])
}

@Test func boolUnionIdentical() {
    let result = booleanUnion(squareA(), squareA())
    assertRegion(result, expectedArea: 100.0,
                 insidePts: [(5, 5)], outsidePts: [(11, 11)],
                 expectedBbox: (0, 0, 10, 10))
}

@Test func boolIntersectIdentical() {
    let result = booleanIntersect(squareA(), squareA())
    assertRegion(result, expectedArea: 100.0,
                 insidePts: [(5, 5)], outsidePts: [(11, 11)],
                 expectedBbox: (0, 0, 10, 10))
}

@Test func boolSubtractIdenticalEmpty() {
    assertEmpty(booleanSubtract(squareA(), squareA()))
}

@Test func boolExcludeIdenticalEmpty() {
    assertEmpty(booleanExclude(squareA(), squareA()))
}

// MARK: - Inner / contained

@Test func boolUnionWithInner() {
    let result = booleanUnion(squareA(), squareInside())
    assertRegion(result, expectedArea: 100.0,
                 insidePts: [(5, 5), (4, 4)], outsidePts: [(11, 11)],
                 expectedBbox: (0, 0, 10, 10))
}

@Test func boolIntersectWithInner() {
    let result = booleanIntersect(squareA(), squareInside())
    assertRegion(result, expectedArea: 16.0,
                 insidePts: [(5, 5)], outsidePts: [(2, 2), (8, 8)],
                 expectedBbox: (3, 3, 4, 4))
}

@Test func boolSubtractInnerCreatesHole() {
    let result = booleanSubtract(squareA(), squareInside())
    assertRegion(result, expectedArea: 100.0 - 16.0,
                 insidePts: [(1, 1), (9, 9), (1, 9), (9, 1)],
                 outsidePts: [(5, 5)],
                 expectedBbox: (0, 0, 10, 10))
}

// MARK: - Overlapping

@Test func boolUnionOverlapping() {
    let result = booleanUnion(squareA(), squareBOverlap())
    assertRegion(result, expectedArea: 175.0,
                 insidePts: [(2, 2), (12, 12), (7, 7)],
                 outsidePts: [(2, 12), (12, 2)],
                 expectedBbox: (0, 0, 15, 15))
}

@Test func boolIntersectOverlapping() {
    let result = booleanIntersect(squareA(), squareBOverlap())
    assertRegion(result, expectedArea: 25.0,
                 insidePts: [(7, 7)], outsidePts: [(2, 2), (12, 12)],
                 expectedBbox: (5, 5, 5, 5))
}

@Test func boolSubtractOverlapLeavesL() {
    let result = booleanSubtract(squareA(), squareBOverlap())
    assertRegion(result, expectedArea: 75.0,
                 insidePts: [(2, 2), (2, 8), (8, 2)],
                 outsidePts: [(7, 7), (12, 12)],
                 expectedBbox: (0, 0, 10, 10))
}

@Test func boolExcludeOverlapping() {
    let result = booleanExclude(squareA(), squareBOverlap())
    assertRegion(result, expectedArea: 150.0,
                 insidePts: [(2, 2), (12, 12)], outsidePts: [(7, 7)],
                 expectedBbox: (0, 0, 15, 15))
}

// MARK: - Touching cases

@Test func boolUnionEdgeTouching() {
    let result = booleanUnion(squareA(), squareEdgeTouching())
    assertRegion(result, expectedArea: 200.0,
                 insidePts: [(5, 5), (15, 5)], outsidePts: [(-1, 5), (25, 5)],
                 expectedBbox: (0, 0, 20, 10))
}

@Test func boolIntersectEdgeTouchingEmpty() {
    assertEmpty(booleanIntersect(squareA(), squareEdgeTouching()))
}

@Test func boolUnionVertexTouching() {
    let result = booleanUnion(squareA(), squareVertexTouching())
    assertRegion(result, expectedArea: 200.0,
                 insidePts: [(5, 5), (15, 15)], outsidePts: [(-1, -1), (5, 15)])
}

// MARK: - Empty operands

@Test func boolUnionWithEmpty() {
    let result = booleanUnion(squareA(), [])
    assertRegion(result, expectedArea: 100.0, insidePts: [(5, 5)], outsidePts: [(15, 5)],
                 expectedBbox: (0, 0, 10, 10))
}

@Test func boolIntersectWithEmpty() {
    assertEmpty(booleanIntersect(squareA(), []))
}

@Test func boolSubtractEmptyFromA() {
    let result = booleanSubtract(squareA(), [])
    assertRegion(result, expectedArea: 100.0, insidePts: [(5, 5)],
                 expectedBbox: (0, 0, 10, 10))
}

@Test func boolSubtractAFromEmpty() {
    assertEmpty(booleanSubtract([], squareA()))
}

// MARK: - Property tests

private let propertySampleGrid: [(Double, Double)] = {
    var pts: [(Double, Double)] = []
    for i in -2...18 {
        for j in -2...18 {
            pts.append((Double(i) + 0.5, Double(j) + 0.5))
        }
    }
    return pts
}()

private func regionsEqual(_ p: BoolPolygonSet, _ q: BoolPolygonSet) -> Bool {
    if !approxEqT(polygonSetAreaT(p), polygonSetAreaT(q)) { return false }
    for pt in propertySampleGrid {
        if pointInPolygonSetT(p, pt) != pointInPolygonSetT(q, pt) { return false }
    }
    let pb = polygonSetBboxT(p)
    let qb = polygonSetBboxT(q)
    switch (pb, qb) {
    case (nil, nil): return true
    case (.some, nil), (nil, .some): return false
    case (.some(let a), .some(let b)):
        return approxEqT(a.0, b.0) && approxEqT(a.1, b.1) && approxEqT(a.2, b.2) && approxEqT(a.3, b.3)
    }
}

@Test func boolUnionCommutativeOverlapping() {
    #expect(regionsEqual(booleanUnion(squareA(), squareBOverlap()),
                         booleanUnion(squareBOverlap(), squareA())))
}

@Test func boolIntersectCommutativeOverlapping() {
    #expect(regionsEqual(booleanIntersect(squareA(), squareBOverlap()),
                         booleanIntersect(squareBOverlap(), squareA())))
}

@Test func boolExcludeCommutativeOverlapping() {
    #expect(regionsEqual(booleanExclude(squareA(), squareBOverlap()),
                         booleanExclude(squareBOverlap(), squareA())))
}

@Test func boolDecompositionOverlapping() {
    let a = squareA()
    let b = squareBOverlap()
    let lhs = booleanUnion(booleanSubtract(a, b), booleanIntersect(a, b))
    #expect(regionsEqual(lhs, a))
}

@Test func boolExcludeInvolutionOverlapping() {
    let a = squareA()
    let b = squareBOverlap()
    let result = booleanExclude(booleanExclude(a, b), b)
    #expect(regionsEqual(result, a))
}

// MARK: - Associativity

private func vennA() -> BoolPolygonSet {
    [[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]]
}
private func vennB() -> BoolPolygonSet {
    [[(6.0, 0.0), (16.0, 0.0), (16.0, 10.0), (6.0, 10.0)]]
}
private func vennC() -> BoolPolygonSet {
    [[(3.0, 6.0), (13.0, 6.0), (13.0, 16.0), (3.0, 16.0)]]
}

@Test func boolUnionAssociativeThreeSquares() {
    let lhs = booleanUnion(booleanUnion(vennA(), vennB()), vennC())
    let rhs = booleanUnion(vennA(), booleanUnion(vennB(), vennC()))
    #expect(regionsEqual(lhs, rhs))
}

@Test func boolIntersectAssociativeThreeSquares() {
    let lhs = booleanIntersect(booleanIntersect(vennA(), vennB()), vennC())
    let rhs = booleanIntersect(vennA(), booleanIntersect(vennB(), vennC()))
    #expect(regionsEqual(lhs, rhs))
}

@Test func boolExcludeAssociativeThreeSquares() {
    let lhs = booleanExclude(booleanExclude(vennA(), vennB()), vennC())
    let rhs = booleanExclude(vennA(), booleanExclude(vennB(), vennC()))
    #expect(regionsEqual(lhs, rhs))
}

// MARK: - Shared-edge regression

@Test func sharedEdgesAllOps() {
    let a: BoolPolygonSet = [[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]]
    let b: BoolPolygonSet = [[(5.0, 0.0), (15.0, 0.0), (15.0, 10.0), (5.0, 10.0)]]
    #expect(approxEqT(polygonSetAreaT(booleanUnion(a, b)), 150.0))
    #expect(approxEqT(polygonSetAreaT(booleanIntersect(a, b)), 50.0))
    #expect(approxEqT(polygonSetAreaT(booleanSubtract(a, b)), 50.0))
    #expect(approxEqT(polygonSetAreaT(booleanSubtract(b, a)), 50.0))
    #expect(approxEqT(polygonSetAreaT(booleanExclude(a, b)), 100.0))
}

// MARK: - Self-intersecting input (bowtie)

private func bowtie() -> BoolPolygonSet {
    [[(0.0, 0.0), (10.0, 10.0), (10.0, 0.0), (0.0, 10.0)]]
}

@Test func boolUnionBowtieWithEmpty() {
    let result = booleanUnion(bowtie(), [])
    #expect(approxEqT(polygonSetAreaT(result), 50.0))
}

@Test func boolUnionBowtieWithCoveringRect() {
    let rect: BoolPolygonSet = [[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]]
    #expect(approxEqT(polygonSetAreaT(booleanUnion(bowtie(), rect)), 100.0))
}

@Test func boolIntersectBowtieBottomHalf() {
    let rect: BoolPolygonSet = [[(0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (0.0, 5.0)]]
    let result = booleanIntersect(bowtie(), rect)
    #expect(approxEqT(polygonSetAreaT(result), 25.0))
}

@Test func boolSubtractRectFromBowtie() {
    let rect: BoolPolygonSet = [[(0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (0.0, 5.0)]]
    let result = booleanSubtract(bowtie(), rect)
    #expect(approxEqT(polygonSetAreaT(result), 25.0))
}

// MARK: - Perturbation tests

private func perturbedFixture(_ delta: Double) -> (BoolPolygonSet, BoolPolygonSet) {
    let a: BoolPolygonSet = [[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]]
    let b: BoolPolygonSet = [[(5.0, delta), (15.0, delta), (15.0, 10.0 + delta), (5.0, 10.0 + delta)]]
    return (a, b)
}

private func checkPerturbation(_ delta: Double) {
    let (a, b) = perturbedFixture(delta)
    let u = booleanUnion(a, b)
    let s = booleanSubtract(a, b)
    let uOk = abs(polygonSetAreaT(u) - 150.0) < 0.1
    let sOk = abs(polygonSetAreaT(s) - 50.0) < 0.1
    #expect(uOk, "delta \(delta): union area \(polygonSetAreaT(u)) not within 0.1 of 150")
    #expect(sOk, "delta \(delta): subtract area \(polygonSetAreaT(s)) not within 0.1 of 50")
}

@Test func perturb1eMinus15() { checkPerturbation(1e-15) }
@Test func perturb1eMinus11() { checkPerturbation(1e-11) }
@Test func perturb1eMinus10() { checkPerturbation(1e-10) }
@Test func perturb1eMinus8()  { checkPerturbation(1e-8)  }
@Test func perturb1eMinus6()  { checkPerturbation(1e-6)  }
@Test func perturb1eMinus3()  { checkPerturbation(1e-3)  }

// MARK: - Turned shapes: every edge line shared up to rounding only

private struct GridCell: Hashable { let x: Int; let y: Int; let upper: Bool }
private typealias CellShape = (cells: Set<GridCell>, rings: BoolPolygonSet)

/// Sets of grid cells, turned: the region is known exactly (a set of half
/// cells: a cell is cut along its rising diagonal) while the shared edges
/// are collinear only up to rounding. The first operand is two overlapping
/// rings read non-zero. Two operations in a row, because the second takes an
/// operand with vertices the first one made. Judged at a point inside every
/// half cell. Half the turns are 0, 30 or 45 degrees; at 45 a diagonal is
/// upright up to rounding.
///
/// Before 2026-12-16 this fixture gave wrong regions, and some of its
/// unions never returned. The twin of Rust's
/// `turned_cells_keep_their_region_through_two_operations`, on the same
/// generator.
@Test func turnedCellsKeepTheirRegionThroughTwoOperations() {
    var seed: UInt64 = 508
    func next(_ n: UInt64) -> Int {
        seed = seed &* 6364136223846793005 &+ 1442695040888963407
        return Int((seed >> 33) % n)
    }
    func apply(
        _ op: Int, _ a: Set<GridCell>, _ b: Set<GridCell>,
        _ p: BoolRuledPolygonSet, _ q: BoolRuledPolygonSet
    ) -> CellShape {
        switch op {
        case 0: return (a.union(b), booleanUnionRuled(p, q))
        case 1: return (a.intersection(b), booleanIntersectRuled(p, q))
        case 2: return (a.subtracting(b), booleanSubtractRuled(p, q))
        default: return (a.symmetricDifference(b), booleanExcludeRuled(p, q))
        }
    }
    for trial in 0..<600 {
        let degrees: Double
        switch next(6) {
        case 0: degrees = 0
        case 1: degrees = 30
        case 2: degrees = 45
        default: degrees = Double(next(360))
        }
        let turn = degrees * (Double.pi / 180)
        let size = [10.0, 20.0, 50.0][next(3)]
        let off = Double(next(500))
        func at(_ x: Double, _ y: Double) -> (Double, Double) {
            let (x, y) = (x * size, y * size)
            return (x * cos(turn) - y * sin(turn) + off, x * sin(turn) + y * cos(turn) + off)
        }
        let shapes: [CellShape] = (0..<4).map { _ in
            let (x, y) = (next(5), next(5))
            let w = 1 + next(4)
            let h = 1 + next(4)
            // A rectangle, or the triangle under the diagonal of a square.
            let cut = next(2) == 0
            let r = x + w
            let t = cut ? y + w : y + h
            var cells = Set<GridCell>()
            for i in x..<r {
                for j in y..<t {
                    let above = cut && j - y >= i - x
                    if !above { cells.insert(GridCell(x: i, y: j, upper: true)) }
                    if !above || j - y == i - x { cells.insert(GridCell(x: i, y: j, upper: false)) }
                }
            }
            let corners = cut ? [(x, y), (r, y), (r, t)] : [(x, y), (r, y), (r, t), (x, t)]
            return (cells, [corners.map { at(Double($0.0), Double($0.1)) }])
        }
        let first = next(4)
        let second = next(4)
        let pair = BoolRuledPolygonSet.nonZero(shapes[0].rings + shapes[1].rings)
        let one = apply(
            first, shapes[0].cells.union(shapes[1].cells), shapes[2].cells,
            pair, .evenOdd(shapes[2].rings))
        let out = apply(
            second, one.cells, shapes[3].cells, .evenOdd(one.rings), .evenOdd(shapes[3].rings))
        var wrong: [GridCell] = []
        for i in -1..<10 {
            for j in -1..<10 {
                for upper in [false, true] {
                    let p = at(Double(i) + (upper ? 0.3 : 0.7), Double(j) + (upper ? 0.7 : 0.3))
                    let cell = GridCell(x: i, y: j, upper: upper)
                    if pointInPolygonSetT(out.rings, p) != out.cells.contains(cell) { wrong.append(cell) }
                }
            }
        }
        #expect(wrong.isEmpty, "trial \(trial), operations \(first), \(second): \(wrong) in \(out.rings)")
    }
}

/// The smallest distance between two consecutive points of any ring, the
/// wrap included.
private func closestNeighbours(_ rings: BoolPolygonSet) -> Double {
    var least = Double.infinity
    for ring in rings {
        for i in 0..<ring.count {
            let (p, q) = (ring[i], ring[(i + 1) % ring.count])
            least = min(least, hypot(p.0 - q.0, p.1 - q.1))
        }
    }
    return least
}

/// Three bars on one base line, turned, joined by two unions. Each operation
/// rounds to its own grid, so a corner where two edges meet only up to
/// rounding came out as two points a step apart (about 5e-7 here): not seen
/// when drawn, met as two anchors when the corner is dragged. Before
/// 2026-12-16, 26 of these 150 did in the reference. The twin of Rust's
/// `a_turned_corner_is_one_point`, on the same generator.
@Test func aTurnedCornerIsOnePoint() {
    var seed: UInt64 = 514
    func next(_ n: UInt64) -> Int {
        seed = seed &* 6364136223846793005 &+ 1442695040888963407
        return Int((seed >> 33) % n)
    }
    for trial in 0..<150 {
        let turn = [15.0, 20.0, 30.0, 45.0][next(4)] * (Double.pi / 180)
        let (c, s) = (cos(turn), sin(turn))
        func at(_ x: Double, _ y: Double) -> (Double, Double) {
            let (x, y) = (x - 200, y - 150)
            return (x * c - y * s + 200, x * s + y * c + 150)
        }
        var bars: [BoolRing] = []
        var x = 80.0
        for _ in 0..<3 {
            let w = 10 * (4 + next(8))
            let h = Double(10 * (3 + next(9)))
            let wf = Double(w)
            bars.append([at(x, 200 - h), at(x + wf, 200 - h), at(x + wf, 200), at(x, 200)])
            x += Double(10 * (2 + next(UInt64(w / 10 - 2))))
        }
        var rings: BoolPolygonSet = [bars[0]]
        for bar in bars[1...] {
            rings = booleanUnionRuled(.evenOdd(rings), .evenOdd([bar]))
            let gap = closestNeighbours(rings)
            #expect(gap > 1e-3, "trial \(trial): two points \(gap) apart in \(rings)")
        }
    }
}

/// Four steps on both axes is the same corner; five is not. A run of close
/// points is judged against the point KEPT, so it thins out rather than
/// collapsing: (25, 5) is a step from (24, 4), which went, and five from
/// (20, 0), which stayed. The wrap is judged too, keeping the first point,
/// until the last point is far from it: in `around` the last two points are
/// eight apart and both four from the first. A ring left with fewer than
/// three points goes.
@Test func aPointWithinFourStepsOfThePointKeptBeforeItIsDropped() {
    let ring: BoolRing = [
        (0.0, 0.0), (4.0, 0.0), (20.0, 0.0), (24.0, 4.0), (25.0, 5.0),
        (20.0, 20.0), (0.0, 20.0), (0.0, 4.0),
    ]
    let speck: BoolRing = [(40.0, 40.0), (44.0, 40.0), (44.0, 44.0)]
    let out = dropNeighbouringPoints([ring, speck], grid: 1.0)
    #expect(out.count == 1)
    #expect(out.first.map { $0.map { [$0.0, $0.1] } } == [[0, 0], [20, 0], [25, 5], [20, 20], [0, 20]])
    let apart: BoolRing = [(0.0, 0.0), (5.0, 0.0), (5.0, 5.0), (0.0, 5.0)]
    let kept = dropNeighbouringPoints([apart], grid: 1.0)
    #expect(kept.count == 1)
    #expect(kept.first.map { $0.map { [$0.0, $0.1] } } == apart.map { [$0.0, $0.1] })
    let around: BoolRing = [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0), (-4.0, 4.0), (4.0, -4.0)]
    let closed = dropNeighbouringPoints([around], grid: 1.0)
    #expect(closed.count == 1)
    #expect(closed.first.map { $0.map { [$0.0, $0.1] } } == [[0, 0], [20, 0], [20, 20], [0, 20]])
}

/// Two rings of one operand that share an edge are one region across it:
/// the sweep is given the edges that bound the set, not all of them.
@Test func anEdgeAnOperandHoldsTwiceBoundsNothing() {
    let halves: BoolPolygonSet = [
        [(0.0, 0.0), (5.0, 0.0), (5.0, 8.0), (0.0, 8.0)],
        [(5.0, 0.0), (9.0, 0.0), (9.0, 8.0), (5.0, 8.0)],
    ]
    let inner: BoolPolygonSet = [[(5.0, 0.0), (7.0, 0.0), (7.0, 8.0), (5.0, 8.0)]]
    #expect(approxEqT(polygonSetAreaT(booleanSubtract(halves, inner)), 56.0))
    let all = booleanUnion(halves, inner)
    #expect(approxEqT(polygonSetAreaT(all), 72.0))
    #expect(all.count == 1)
}

// MARK: - Hole / non-axis-aligned / non-commutativity coverage
// Backported from jas_dioxus/src/algorithms/boolean.rs

@Test func intersectWithHoledPolygonPreservesHole() {
    // Donut: outer 10x10 minus inner 4x4.
    let donut: BoolPolygonSet = [
        [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)],
        [(3.0, 3.0), (7.0, 3.0), (7.0, 7.0), (3.0, 7.0)],
    ]
    let clip: BoolPolygonSet = [[(5.0, 0.0), (10.0, 0.0), (10.0, 10.0), (5.0, 10.0)]]
    let result = booleanIntersect(donut, clip)
    // Right half of outer (50) minus right half of hole (8) = 42.
    assertRegion(result, expectedArea: 42.0,
                 insidePts: [(6, 1), (8, 8), (9, 5)],
                 outsidePts: [(5.5, 5), (1, 1)],
                 expectedBbox: (5, 0, 5, 10))
}

@Test func triangleIntersectSquareClipsCorner() {
    let triangle: BoolPolygonSet = [[(0.0, 0.0), (10.0, 0.0), (0.0, 10.0)]]
    let result = booleanIntersect(squareA(), triangle)
    assertRegion(result, expectedArea: 50.0,
                 insidePts: [(1, 1), (3, 3)],
                 outsidePts: [(8, 8), (6, 6)],
                 expectedBbox: (0, 0, 10, 10))
}

@Test func triangleSubtractSquareLeavesOtherTriangle() {
    let triangle: BoolPolygonSet = [[(0.0, 0.0), (10.0, 0.0), (0.0, 10.0)]]
    let result = booleanSubtract(squareA(), triangle)
    assertRegion(result, expectedArea: 50.0,
                 insidePts: [(8, 8), (7, 5)],
                 outsidePts: [(1, 1), (3, 3)],
                 expectedBbox: (0, 0, 10, 10))
}

@Test func subtractEdgeTouchingReturnsAUnchanged() {
    let result = booleanSubtract(squareA(), squareEdgeTouching())
    assertRegion(result, expectedArea: 100.0,
                 insidePts: [(5, 5)], outsidePts: [(15, 5)],
                 expectedBbox: (0, 0, 10, 10))
}

@Test func boolSubtractIsNotCommutative() {
    let a = squareA()
    let b = squareBOverlap()
    let ab = booleanSubtract(a, b)
    let ba = booleanSubtract(b, a)
    // Same area (75 each) but different regions.
    #expect(!regionsEqual(ab, ba))
}

@Test func boolSubtractIsNotAssociative() {
    // (a - b) - b = a - b ; a - (b - b) = a
    let a = squareA()
    let b = squareBOverlap()
    let c = squareBOverlap()
    let lhs = booleanSubtract(booleanSubtract(a, b), c)
    let rhs = booleanSubtract(a, booleanSubtract(b, c))
    #expect(!regionsEqual(lhs, rhs))
}

// MARK: - Normalizer tests

private func totalArea(_ ps: BoolPolygonSet) -> Double {
    ps.map { abs(ringSignedAreaT($0)) }.reduce(0.0, +)
}

@Test func normSimpleSquarePassesThrough() {
    let input: BoolPolygonSet = [[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]]
    let out = normalize(input, .nonzero)
    #expect(out.count == 1)
    #expect(approxEqT(totalArea(out), 100.0))
}

@Test func normSimpleTrianglePassesThrough() {
    let input: BoolPolygonSet = [[(0.0, 0.0), (10.0, 0.0), (5.0, 10.0)]]
    let out = normalize(input, .nonzero)
    #expect(out.count == 1)
    #expect(approxEqT(totalArea(out), 50.0))
}

@Test func normEmptyInputYieldsEmpty() {
    #expect(normalize([], .nonzero).isEmpty)
}

@Test func normRingFewerThanThreeDropped() {
    #expect(normalize([[(0.0, 0.0), (10.0, 0.0)]], .nonzero).isEmpty)
}

@Test func normConsecutiveDuplicatesDeduped() {
    let input: BoolPolygonSet = [[
        (0.0, 0.0), (0.0, 0.0), (10.0, 0.0), (10.0, 10.0),
        (10.0, 10.0), (0.0, 10.0)
    ]]
    let out = normalize(input, .nonzero)
    #expect(out.count == 1)
    #expect(out[0].count == 4)
    #expect(approxEqT(totalArea(out), 100.0))
}

@Test func normFigureEightBecomesTwoTriangles() {
    let input: BoolPolygonSet = [[(0.0, 0.0), (10.0, 10.0), (10.0, 0.0), (0.0, 10.0)]]
    let out = normalize(input, .nonzero)
    #expect(out.count == 2)
    #expect(approxEqT(totalArea(out), 50.0))
    for r in out { #expect(r.count == 3) }
}

// MARK: - The carried-rule law, clauses 1 and 4
//
// Twins of `a_bare_polygon_set_reads_as_even_odd` and
// `generated_results_declare_even_odd` in
// jas_dioxus/src/algorithms/boolean.rs.

@Test func boolBarePolygonSetReadsAsEvenOdd() {
    // Clause 1's standing convention, pinned so the four bare entry
    // points cannot quietly change which rule they assume.
    #expect(BoolRuledPolygonSet([]).rule == .evenodd)

    // The bare booleanSubtract must therefore agree with the ruled call
    // that spells even-odd out. Operand a is a donut drawn the natural
    // way (two CCW rings); under even-odd its middle is a hole, so
    // subtracting a strip below the hole leaves 20*17 - 100 = 240 over
    // two rings.
    let a: BoolPolygonSet = [
        [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0), (0.0, 20.0)],
        [(5.0, 5.0), (15.0, 5.0), (15.0, 15.0), (5.0, 15.0)],
    ]
    let b: BoolPolygonSet = [
        [(0.0, 0.0), (20.0, 0.0), (20.0, 3.0), (0.0, 3.0)]
    ]
    let bare = booleanSubtract(a, b)
    let ruled = booleanSubtractRuled(.evenOdd(a), .evenOdd(b))
    #expect(bare.count == ruled.count)
    #expect(approxEqT(totalArea(bare), totalArea(ruled)))
    #expect(bare.count == 2)
    // totalArea sums ABSOLUTE ring areas, so the donut-with-strip-cut
    // reads 340 (outer) + 100 (hole) = 440; the net filled region is
    // 340 - 100 = 240.
    #expect(approxEqT(totalArea(bare), 440.0))

    // And the non-zero reading of the SAME rings is genuinely
    // different — otherwise carrying the rule would be theatre.
    let nz = booleanSubtractRuled(.nonZero(a), .evenOdd(b))
    #expect(nz.count == 1)
    #expect(approxEqT(totalArea(nz), 340.0))
}

@Test func boolGeneratedResultsDeclareEvenOdd() {
    // Clause 4: what applyDestructiveBoolean stamps on a multi-ring
    // result, named in one place rather than left as a literal.
    #expect(boolResultFillRule == .evenodd)
}


// MARK: - The pinch split (BOOLEAN.md multi-ring section)
//
// Twins of `exclude_of_corner_overlapping_squares_gives_two_simple_lobes`
// and `splitting_a_pinched_ring_preserves_the_region` in
// jas_dioxus/src/algorithms/boolean.rs, derivations included.

private func shoelaceT(_ ring: BoolRing) -> Double {
    if ring.count < 3 { return 0 }
    var sum = 0.0
    let n = ring.count
    for i in 0..<n {
        let (x1, y1) = ring[i]
        let (x2, y2) = ring[(i + 1) % n]
        sum += x1 * y2 - x2 * y1
    }
    return sum / 2.0
}

/// Rotate a ring so its lexicographically smallest vertex is first, so a
/// test can pin a vertex sequence without pinning where the walk started.
private func rotatedT(_ ring: BoolRing) -> BoolRing {
    let n = ring.count
    var best = 0
    for i in 1..<n {
        let b = ring[best]
        let q = ring[i]
        if q.0 < b.0 || (q.0 == b.0 && q.1 < b.1) { best = i }
    }
    return (0..<n).map { ring[(best + $0) % n] }
}

private func hasRepeatT(_ ring: BoolRing) -> Bool {
    for j in 1..<max(ring.count, 1) {
        for i in 0..<j where ring[i] == ring[j] { return true }
    }
    return false
}

private func ringsEqualT(_ a: BoolRing, _ b: BoolRing) -> Bool {
    a.count == b.count && zip(a, b).allSatisfy { $0.0 == $1.0 && $0.1 == $1.1 }
}

@Test func excludeOfCornerOverlappingSquaresGivesTwoSimpleLobes() {
    // The case that used to be a corpus known-gap. EXCLUDE of [0,10]^2
    // and [5,15]^2: the overlap [5,10]^2 drops out, leaving two L-shapes
    // that touch ONLY at the isolated points (10,5) and (5,10).
    //
    // Derivation, from first principles rather than from the
    // implementation:
    //   lower-left L = [0,10]^2 minus [5,10]^2, boundary
    //     (0,0) (10,0) (10,5) (5,5) (5,10) (0,10)
    //     shoelace 0 + 50 + 25 + 25 + 50 + 0 = 150 -> area 75
    //   upper-right L = [5,15]^2 minus [5,10]^2, boundary
    //     (10,5) (15,5) (15,15) (5,15) (5,10) (10,10)
    //     shoelace -25 + 150 + 150 - 25 - 50 - 50 = 150 -> area 75
    // 75 + 75 = 150 = 100 + 100 - 2*25, as XOR demands. Two rings, both
    // simple. The sweep alone returns ONE twelve-vertex ring visiting
    // each pinch twice - same region, wrong topology - because
    // connectEdges cannot tell which lobe it is on at a pinch.
    let a: BoolPolygonSet = [[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]]
    let b: BoolPolygonSet = [[(5.0, 5.0), (15.0, 5.0), (15.0, 15.0), (5.0, 15.0)]]
    let out = booleanExclude(a, b)
    #expect(out.count == 2)
    let got = out.map { rotatedT($0) }.sorted { x, y in
        if x[0].0 != y[0].0 { return x[0].0 < y[0].0 }
        return x[0].1 < y[0].1
    }
    #expect(ringsEqualT(got[0], [
        (0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (5.0, 5.0), (5.0, 10.0), (0.0, 10.0),
    ]))
    #expect(ringsEqualT(got[1], [
        (5.0, 10.0), (10.0, 10.0), (10.0, 5.0), (15.0, 5.0), (15.0, 15.0), (5.0, 15.0),
    ]))
    for r in out {
        #expect(abs(abs(shoelaceT(r)) - 75.0) < EPS)
        #expect(!hasRepeatT(r))
    }
}

@Test func splittingAPinchedRingPreservesTheRegion() {
    // The post-pass in isolation, on a hand-built pinch: two unit
    // squares joined at (1,1), traced as ONE ring visiting (1,1) twice.
    //   (0,0) (1,0) (1,1) (2,1) (2,2) (1,2) (1,1) (0,1)
    //
    // Derivation. Cutting at the repeat gives the span between the two
    // occurrences - (1,1) (2,1) (2,2) (1,2), the upper-right unit
    // square, shoelace -1 + 2 + 2 - 1 = 2 -> area 1 - and the remainder
    // with the duplicate kept once - (0,0) (1,0) (1,1) (0,1), the
    // lower-left unit square, area 1. Two rings of 1, total 2, exactly
    // the original's total: the cut invents no geometry.
    let pinched: BoolRing = [
        (0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (2.0, 1.0),
        (2.0, 2.0), (1.0, 2.0), (1.0, 1.0), (0.0, 1.0),
    ]
    let before = abs(shoelaceT(pinched))
    let out = splitPinchedRings([pinched])
    #expect(out.count == 2)
    let after = out.map { abs(shoelaceT($0)) }.reduce(0, +)
    #expect(abs(after - before) < EPS)
    #expect(abs(after - 2.0) < EPS)
    for r in out {
        #expect(abs(abs(shoelaceT(r)) - 1.0) < EPS)
        #expect(!hasRepeatT(r))
    }
    // A ring with no repeat is returned untouched, in place.
    let clean: BoolRing = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)]
    let kept = splitPinchedRings([clean])
    #expect(kept.count == 1)
    #expect(ringsEqualT(kept[0], clean))
}

// MARK: - Two rings of one operand that share part of an edge (cross-port)
//
// `eventLess` used to TIE on this subject: two right events at (3,3) with
// the same point, direction, line and polygon. The queue order then decided
// the region (area 1.5 instead of 2.0 for the difference below). Conformed,
// the shared part is one edge held twice, which bounds nothing, and no two
// events tie. The twins are the `boolean_sweep_queue_tie_order` tests in
// jas_dioxus/src/algorithms/boolean.rs; both pin the exact rings.

/// Subject carries TWO rings that touch along x = 3, y in [2,3]:
///   R1 = [2,3] x [1,3]   R2 = [3,4] x [2,3]
/// Both own a vertex at (3,3), and the vertical edge arriving there from
/// below is collinear in each — R1's from (3,1), R2's from (3,2).
private let tieSubject: BoolPolygonSet = [
    [(2.0, 1.0), (3.0, 1.0), (3.0, 3.0), (2.0, 3.0)],
    [(3.0, 2.0), (4.0, 2.0), (4.0, 3.0), (3.0, 3.0)],
]
private let tieClipping: BoolPolygonSet = [
    [(1.0, 2.0), (3.0, 2.0), (3.0, 5.0), (1.0, 5.0)],
]

/// Every coordinate of the two operands is a multiple of this.
private let tieGrid = 1.0 / 1024.0

@Test func conformedEdgesNeverTieInTheQueue() {
    let both = conform([tieSubject, tieClipping], spacing: tieGrid)
    var sweep = BoolSweep()
    sweep.addPolygonSet(both[0], .subject)
    sweep.addPolygonSet(both[1], .clipping)
    for i in 0..<sweep.events.count {
        for j in (i + 1)..<sweep.events.count {
            #expect(
                eventLess(sweep.events, i, j) || eventLess(sweep.events, j, i),
                "events \(i) and \(j) tie")
        }
    }
}

@Test func booleanSweepQueueTieOrder() {
    // DIFFERENCE. Subject region is the 1x2 plus the 1x1 = area 3; the
    // clip covers x in [1,3], y in [2,5]; so subject minus clip is
    // [2,3]x[1,2] (area 1) plus [3,4]x[2,3] (area 1) = area 2.
    //
    // runBooleanSweep, not booleanSubtract: the normalizer would fuse the
    // two touching subject rings into one L before the sweep ever sees
    // them, and the tie with it.
    let out = runBooleanSweep(tieSubject, tieClipping, grid: tieGrid, .difference)
    #expect(abs(polygonSetArea(out) - 2.0) < EPS)
    #expect(out.count == 2)
    let got = out.map { rotatedT($0) }.sorted { x, y in
        if x[0].0 != y[0].0 { return x[0].0 < y[0].0 }
        return x[0].1 < y[0].1
    }
    // Both rings are squares. Pop the tie the other way and the second
    // becomes the TRIANGLE (2,1) (3,1) (3,2) — area 1.5 overall, a wrong
    // region, which is why this is pinned vertex for vertex.
    #expect(ringsEqualT(got[0], [(2.0, 1.0), (3.0, 1.0), (3.0, 2.0), (2.0, 2.0)]))
    #expect(ringsEqualT(got[1], [(3.0, 2.0), (4.0, 2.0), (4.0, 3.0), (3.0, 3.0)]))
}

@Test func booleanSweepQueueTieOrderUnion() {
    // UNION of the same pair: the L-shaped subject plus the clip
    // rectangle. Area 3 + 6 - 1 = 8, one ring.
    let out = runBooleanSweep(tieSubject, tieClipping, grid: tieGrid, .union)
    #expect(abs(polygonSetArea(out) - 8.0) < EPS)
    #expect(out.count == 1)
    #expect(ringsEqualT(rotatedT(out[0]), [
        (1.0, 2.0), (2.0, 2.0), (2.0, 1.0), (3.0, 1.0), (3.0, 2.0), (4.0, 2.0),
        (4.0, 3.0), (3.0, 3.0), (3.0, 5.0), (1.0, 5.0),
    ]))
}
