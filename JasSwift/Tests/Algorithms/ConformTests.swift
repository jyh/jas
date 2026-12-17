import Testing
@testable import JasLib

// Mirrors the test suite in jas_dioxus/src/algorithms/conform.rs, case for
// case and on the same inputs.

private func equal(_ a: BoolRing, _ b: BoolRing) -> Bool {
    a.count == b.count && zip(a, b).allSatisfy { $0 == $1 }
}

private func equal(_ a: BoolPolygonSet, _ b: BoolPolygonSet) -> Bool {
    a.count == b.count && zip(a, b).allSatisfy { equal($0, $1) }
}

/// Every pair of edges shares no interior point, or is one edge.
private func expectConforms(_ sets: [BoolPolygonSet]) {
    let cells = sets.map { set in
        set.map { ring in ring.map { ConformCell(x: Int($0.0), y: Int($0.1)) } }
    }
    let owned = Set(cells.joined().joined()).sorted()
    #expect(conformCrossings(cells, owned).isEmpty, "an unowned crossing is left")
    for ring in cells.joined() {
        #expect(conformRoute(ring, owned) == ring, "an edge still passes through an owned cell")
    }
}

@Test func conformRoutesAnEdgeThroughAVertexHalfACellOffIt() {
    // (500, 1) is 0.5 above the edge (0,0)-(1000,1) at x = 500, and the
    // cell's reach across that edge is (1000 + 1) / 2 / 1000 = 0.5005.
    let a: BoolPolygonSet = [[(0, 0), (1000, 1), (1000, 900)]]
    let b: BoolPolygonSet = [[(500, 1), (400, -300), (600, -300)]]
    let out = conform([a, b], spacing: 1)
    #expect(equal(out[0][0], [(0, 0), (500, 1), (1000, 1), (1000, 900)]))
    #expect(equal(out[1], b))
    expectConforms(out)
}

@Test func conformLeavesAVertexAWholeCellOffAnEdgeAlone() {
    // The edge is at y = 2 over x = 500; the vertex under it is at 1.
    let a: BoolPolygonSet = [[(0, 0), (1000, 4), (1000, 900)]]
    let b: BoolPolygonSet = [[(500, 1), (400, -300), (600, -300)]]
    let out = conform([a, b], spacing: 1)
    #expect(equal(out[0], a) && equal(out[1], b))
}

@Test func conformGivesACornerWhereFourCellsMeetToTheUpperRightOne() {
    // The edge (0,3)-(3,0) runs through the corner (1.5, 1.5) of the cells
    // of both (1,1) and (2,2), and through nothing else of them.
    let a: BoolPolygonSet = [[(0, 3), (3, 0), (40, 40)]]
    let b: BoolPolygonSet = [[(1, 1), (-5, -4), (-4, -5)]]
    let c: BoolPolygonSet = [[(2, 2), (8, 9), (9, 8)]]
    let out = conform([a, b, c], spacing: 1)
    #expect(equal(out[0][0], [(0, 3), (2, 2), (3, 0), (40, 40)]))
    #expect(equal(out[1], b) && equal(out[2], c))
    expectConforms(out)
}

@Test func conformSettlesTwoDiagonalsThroughOneCorner() {
    // All four cells round the corner (0.5, 0.5) are owned, and an edge runs
    // through that corner each way.
    let a: BoolPolygonSet = [[(0, 0), (1, 1), (20, 30), (-30, -20)]]
    let b: BoolPolygonSet = [[(0, 1), (1, 0), (20, -30), (-30, 20)]]
    let out = conform([a, b], spacing: 1)
    #expect(equal(Array(out[0][0][..<2]), [(0, 0), (1, 1)]))
    #expect(equal(Array(out[1][0][..<3]), [(0, 1), (1, 1), (1, 0)]))
    expectConforms(out)
}

@Test func conformPutsOneVertexOnBothRingsAtACrossing() {
    let a: BoolPolygonSet = [[(0, 0), (9, 0), (9, 9), (0, 9)]]
    let b: BoolPolygonSet = [[(4, 4), (20, 4), (20, 6), (4, 6)]]
    let out = conform([a, b], spacing: 1)
    #expect(equal(out[0][0], [(0, 0), (9, 0), (9, 4), (9, 6), (9, 9), (0, 9)]))
    #expect(equal(out[1][0], [(4, 4), (9, 4), (20, 4), (20, 6), (9, 6), (4, 6)]))
}

@Test func conformMakesOverlappingEdgesTheSameEdge() {
    // The two long edges lie on one line through the origin before
    // rounding, slope 1/3; (100,33) and (200,67) are its grid points.
    let a: BoolPolygonSet = [[(0, 0), (300, 100), (0, 400)]]
    let b: BoolPolygonSet = [[(100, 33), (200, 67), (200, -90)]]
    let out = conform([a, b], spacing: 1)
    #expect(equal(Array(out[0][0][..<4]), [(0, 0), (100, 33), (200, 67), (300, 100)]))
    #expect(equal(out[1], b))
    expectConforms(out)
}

@Test func conformClosesASliverAndItsRingGoes() {
    let a: BoolPolygonSet = [[(0, 0), (1000, 0), (1000, 800)]]
    let sliver: BoolPolygonSet = [[(0, 0), (1000, 0), (1000, 0)]]
    let out = conform([a, sliver], spacing: 1)
    #expect(equal(out[0], a))
    #expect(out[1].isEmpty)
}

@Test func randomTanglesConform() {
    // Two eight-cornered rings on a 13 by 13 grid: crossings land on owned
    // cells, on corners, and on each other.
    var seed: UInt64 = 13
    func next() -> Double {
        seed = seed &* 6364136223846793005 &+ 1442695040888963407
        return Double((seed >> 33) % 13)
    }
    for _ in 0..<300 {
        let tangle: BoolPolygonSet = (0..<2).map { _ in
            (0..<8).map { _ in
                let x = next()
                return (x, next())
            }
        }
        expectConforms(conform([tangle], spacing: 1))
    }
}

@Test func conformDoesNotDependOnTheOrigin() {
    // 2^40 cells from zero, where an index from zero would overflow.
    let far = Double(1 << 40)
    let a: BoolPolygonSet = [[(far, -far), (far + 90, -far), (far, 90 - far)]]
    let b: BoolPolygonSet = [[(far + 30, -far), (far + 60, -far), (far + 45, -9 - far)]]
    let out = conform([a, b], spacing: 1)
    #expect(out[0][0].count == 5)
    #expect(out[0][0][1] == (far + 30, -far))
}

@Test func conformDoesNotTrapOnAPointThatIsNotANumber() {
    let a: BoolPolygonSet = [[(0, 0), (.nan, 5), (.infinity, -.infinity), (9, 9)]]
    #expect(conform([a], spacing: 1).count == 1)
}
