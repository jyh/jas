import Foundation
import Testing
@testable import JasLib

// Phase 4 of the Swift YAML tool-runtime migration. Covers the shared
// PathOps kernels previously duplicated across tool files.

// MARK: - Basic helpers

@Test func lerpMidpoint() {
    #expect(lerp(0, 10, 0.5) == 5)
    #expect(lerp(4, 8, 0) == 4)
    #expect(lerp(4, 8, 1) == 8)
}

@Test func evalCubicEndpoints() {
    let (sx, sy) = evalCubic(0, 0, 10, 0, 20, 0, 30, 0, 0)
    #expect(sx == 0 && sy == 0)
    let (ex, ey) = evalCubic(0, 0, 10, 0, 20, 0, 30, 0, 1)
    #expect(ex == 30 && ey == 0)
}

@Test func evalCubicMidpointStraightLine() {
    // Control points on the straight line produce the midpoint at t = 0.5.
    let (mx, my) = evalCubic(0, 0, 10, 0, 20, 0, 30, 0, 0.5)
    #expect(abs(mx - 15) < 1e-9 && abs(my) < 1e-9)
}

// MARK: - Endpoint / start-point

@Test func cmdEndpointVariants() {
    #expect(cmdEndpoint(.moveTo(1, 2))! == (1, 2))
    #expect(cmdEndpoint(.lineTo(3, 4))! == (3, 4))
    #expect(cmdEndpoint(.curveTo(x1: 0, y1: 0, x2: 0, y2: 0, x: 5, y: 6))! == (5, 6))
    #expect(cmdEndpoint(.quadTo(x1: 0, y1: 0, x: 7, y: 8))! == (7, 8))
    #expect(cmdEndpoint(.closePath) == nil)
}

// MARK: - Flattening

@Test func flattenWithCmdMapLineSegments() {
    let cmds: [PathCommand] = [.moveTo(0, 0), .lineTo(10, 0), .lineTo(10, 10)]
    let (pts, map) = flattenWithCmdMap(cmds)
    #expect(pts.count == 3)
    #expect(map == [0, 1, 2])
    #expect(pts[0] == (0, 0))
    #expect(pts[1] == (10, 0))
    #expect(pts[2] == (10, 10))
}

@Test func flattenWithCmdMapCurveSamples20Steps() {
    let cmds: [PathCommand] = [
        .moveTo(0, 0),
        .curveTo(x1: 0, y1: 10, x2: 10, y2: 10, x: 10, y: 0),
    ]
    let (pts, map) = flattenWithCmdMap(cmds)
    // 1 point from moveTo + 20 samples from curveTo = 21 total.
    #expect(pts.count == 21)
    // All curve samples tagged with cmd index 1.
    #expect(map.filter { $0 == 1 }.count == 20)
}

// MARK: - Projection

@Test func closestOnLineMidpoint() {
    // Projecting (5, 5) onto segment (0,0)—(10,0).
    let (d, t) = closestOnLine(0, 0, 10, 0, 5, 5)
    #expect(abs(d - 5) < 1e-9)
    #expect(abs(t - 0.5) < 1e-9)
}

@Test func closestOnLineClampedBeforeStart() {
    let (d, t) = closestOnLine(0, 0, 10, 0, -5, 0)
    #expect(abs(d - 5) < 1e-9)
    #expect(t == 0)
}

@Test func closestOnCubicStraightLine() {
    // A cubic that traces the straight line (0,0)-(30,0). Projecting
    // (15, 3) should find t near 0.5 with distance near 3.
    let (d, t) = closestOnCubic(0, 0, 10, 0, 20, 0, 30, 0, 15, 3)
    #expect(abs(d - 3) < 1e-3)
    #expect(abs(t - 0.5) < 1e-2)
}

// MARK: - Projection distances must not overflow
//
// All SIX projection distances in Sources/Geometry/PathOps.swift come from
// Foundation's `hypot` (two in `closestOnLine`, four in `closestOnCubic`),
// matching Rust's six `.hypot` sites in geometry/path_ops.rs. The naive
// `sqrt(dx*dx + dy*dy)` squares first, so at coordinates above ~1e154 every
// distance saturates to +inf — and `closestOnCubic` then compares +inf against
// +inf, which makes its coarse-scan and trisection branches take the wrong
// side.
//
// These four are the FAST-suite copy; the cross-language pin is the
// `path_project` corpus family (test_fixtures/algorithms/path_project.json).
//
// `closestOnCubicDoesNotOverflow` alone pins only two of the four cubic
// sites: it puts the true answer at t = 0, which is also where two of the
// saturating failure modes land (`bestT` starts at 0, so a saturating coarse
// scan never updates it, and a saturating `d2` collapses the trisection onto
// lo = 0). Hence `closestOnCubicPointAboveMiddleDoesNotOverflow` below, whose
// answer is t = 0.5 — far from both.

@Test func closestOnLineDegenerateSegmentDoesNotOverflow() {
    // Zero-length segment at the origin: distance is |p| = 1.414e200.
    let (d, t) = closestOnLine(0, 0, 0, 0, 1e200, 1e200)
    #expect(d.isFinite)
    #expect(abs(d - 1.4142135623730951e200) / 1.4142135623730951e200 < 1e-12)
    #expect(t == 0)
}

@Test func closestOnLineProjectedDistanceDoesNotOverflow() {
    // Segment (0,0)-(1e100,0); the point sits above its midpoint, 1e200 away.
    let (d, t) = closestOnLine(0, 0, 1e100, 0, 5e99, 1e200)
    #expect(d.isFinite)
    #expect(abs(d - 1e200) / 1e200 < 1e-12)
    #expect(abs(t - 0.5) < 1e-9)
}

@Test func closestOnCubicDoesNotOverflow() {
    // A cubic tracing the straight line (0,0)-(1e200,0). The point is 1e200
    // directly above the START, so the closest t is 0 and the distance is
    // 1e200. With saturating distances, no coarse sample beats the initial
    // +inf and the trisection walks `lo` up instead of pulling `hi` down, so
    // t lands near the far end of the first bracket (0.02) instead of 0.
    let (d, t) = closestOnCubic(0, 0, 1e200 / 3, 0, 2e200 / 3, 0, 1e200, 0,
                                0, 1e200)
    #expect(d.isFinite)
    #expect(abs(d - 1e200) / 1e200 < 1e-6)
    #expect(t < 1e-5)
}

@Test func closestOnCubicPointAboveMiddleDoesNotOverflow() {
    // Same cubic, but the point sits 1e200 above the MIDDLE, so the answer is
    // t = 0.5 and the distance is 1e200. Observed values with one saturating
    // site at a time (each reverted on its own):
    //   coarse-scan `d`   -> t = 0.0199969927, d = 1.1092e200 (11% high)
    //   trisection `d1`   -> t = 0.5199939854
    //   trisection `d2`   -> t = 0.4800060146
    //   final `bestDist`  -> d = +inf
    // The `t` expectation is what catches the first three: its 1e-4 bound is
    // 200x tighter than the smallest of their t deviations (0.0199939854). The
    // fourth is caught by `isFinite`. Do not lean on the distance bound alone —
    // for the `d1`/`d2` mutations the relative distance error is only
    // 1.9986e-4, barely past 1e-4.
    let (d, t) = closestOnCubic(0, 0, 1e200 / 3, 0, 2e200 / 3, 0, 1e200, 0,
                                5e199, 1e200)
    #expect(d.isFinite)
    #expect(abs(d - 1e200) / 1e200 < 1e-4)
    #expect(abs(t - 0.5) < 1e-4)
}

@Test func closestSegmentAndTPicksCorrectSegment() {
    let cmds: [PathCommand] = [
        .moveTo(0, 0),
        .lineTo(10, 0),
        .lineTo(10, 10),
    ]
    // (10, 5) sits on the second segment exactly.
    let r = closestSegmentAndT(cmds, 10, 5)!
    #expect(r.0 == 2)
    #expect(abs(r.1 - 0.5) < 1e-9)
}

// MARK: - Splitting

@Test func splitCubicAtHalfReconstructsEndpoints() {
    let (first, second) = splitCubic(0, 0, 0, 10, 10, 10, 10, 0, 0.5)
    // First ends at the curve's midpoint; second ends at the full endpoint.
    #expect(second.4 == 10 && second.5 == 0)
    // The midpoint of a symmetric bell at t=0.5 is (5, 7.5).
    #expect(abs(first.4 - 5) < 1e-9)
    #expect(abs(first.5 - 7.5) < 1e-9)
}

@Test func splitCubicCmdAtProducesTwoCurves() {
    let (a, b) = splitCubicCmdAt((0, 0), 0, 10, 10, 10, 10, 0, 0.5)
    if case .curveTo(_, _, _, _, let x, let y) = a {
        #expect(abs(x - 5) < 1e-9 && abs(y - 7.5) < 1e-9)
    } else { Issue.record("expected curveTo") }
    if case .curveTo(_, _, _, _, let x, let y) = b {
        #expect(x == 10 && y == 0)
    } else { Issue.record("expected curveTo") }
}

@Test func splitQuadCmdAtMidpoint() {
    let (a, b) = splitQuadCmdAt((0, 0), 5, 10, 10, 0, 0.5)
    if case .quadTo(_, _, let x, let y) = a {
        // Midpoint of the quadratic is (5, 5).
        #expect(abs(x - 5) < 1e-9 && abs(y - 5) < 1e-9)
    } else { Issue.record("expected quadTo") }
    if case .quadTo(_, _, let x, let y) = b {
        #expect(x == 10 && y == 0)
    } else { Issue.record("expected quadTo") }
}

// MARK: - Anchor deletion

@Test func deleteAnchorInteriorMerges() {
    // 4 anchors: M, L, L, L — delete middle.
    let cmds: [PathCommand] = [
        .moveTo(0, 0),
        .lineTo(10, 0),
        .lineTo(20, 0),
        .lineTo(30, 0),
    ]
    let r = deleteAnchorFromPath(cmds, 1)!
    #expect(r.count == 3)
    if case .lineTo(let x, _) = r[1] {
        #expect(x == 20)
    } else { Issue.record("expected lineTo after merge") }
}

@Test func deleteAnchorFirstPromotesSecond() {
    let cmds: [PathCommand] = [
        .moveTo(0, 0),
        .lineTo(10, 0),
        .lineTo(20, 0),
    ]
    let r = deleteAnchorFromPath(cmds, 0)!
    if case .moveTo(let x, _) = r[0] {
        #expect(x == 10)
    } else { Issue.record("expected moveTo after promotion") }
}

@Test func deleteAnchorWithTwoAnchorsReturnsNil() {
    let cmds: [PathCommand] = [.moveTo(0, 0), .lineTo(10, 0)]
    #expect(deleteAnchorFromPath(cmds, 0) == nil)
}

// MARK: - Anchor insertion

@Test func insertPointInPathLineSegmentAtHalf() {
    let cmds: [PathCommand] = [.moveTo(0, 0), .lineTo(10, 0)]
    let r = insertPointInPath(cmds, 1, 0.5)
    #expect(r.commands.count == 3)
    #expect(r.anchorX == 5 && r.anchorY == 0)
    #expect(r.firstNewIdx == 1)
}

@Test func insertPointInPathCurveSplit() {
    let cmds: [PathCommand] = [
        .moveTo(0, 0),
        .curveTo(x1: 0, y1: 10, x2: 10, y2: 10, x: 10, y: 0),
    ]
    let r = insertPointInPath(cmds, 1, 0.5)
    // Two curveTos replace the original.
    #expect(r.commands.count == 3)
    if case .curveTo = r.commands[1] {} else { Issue.record("expected curveTo") }
    if case .curveTo = r.commands[2] {} else { Issue.record("expected curveTo") }
    #expect(abs(r.anchorX - 5) < 1e-9)
    #expect(abs(r.anchorY - 7.5) < 1e-9)
}

// MARK: - Eraser

private func erase(_ d: [PathCommand], _ rect: (Double, Double, Double, Double), size: Double = 4) -> [[PathCommand]]? {
    erasePiece(d, place: { ($0, $1) }, rect: rect, size: size)
}

/// The edges of the eraser are inside it; a point on one is not enough to cut there.
/// Twin of Rust `the_eraser_cuts_beside_its_edge_and_not_at_a_corner`.
@Test func theEraserCutsBesideItsEdgeAndNotAtACorner() {
    let line: [PathCommand] = [.moveTo(0, 10), .lineTo(30, 10)]
    let cut: [[PathCommand]] = [[.moveTo(0, 10), .lineTo(10, 10)], [.moveTo(20, 10), .lineTo(30, 10)]]
    #expect(erase(line, (10, 10, 20, 14)) == cut)
    #expect(erase(line, (10, 6, 20, 10)) == cut)
    #expect(erase(line, (10, 10.5, 20, 14)) == nil)
    #expect(erase(line, (10, 6, 20, 9.5)) == nil)
    #expect(erase(line, (30, 6, 34, 14)) == nil, "the line's end is on the eraser's edge, and nothing of it inside")
    #expect(erase([.moveTo(0, 0), .lineTo(20, 20)], (10, 0, 20, 10)) == nil, "the line goes through the eraser's corner alone")
    // A cut that ends at a corner of the path: the corner is said once, whichever way the path runs.
    #expect(erase([.moveTo(0, 10), .lineTo(20, 10), .lineTo(40, 30)], (10, 8, 20, 12))
            == [[.moveTo(0, 10), .lineTo(10, 10)], [.moveTo(20, 10), .lineTo(40, 30)]])
    #expect(erase([.moveTo(40, 30), .lineTo(20, 10), .lineTo(0, 10)], (10, 8, 20, 12))
            == [[.moveTo(40, 30), .lineTo(20, 10)], [.moveTo(10, 10), .lineTo(0, 10)]])
}

/// What is left of a touched piece and is no larger than the eraser, across and down, goes with the cut.
/// Twin of Rust `the_eraser_leaves_nothing_smaller_than_itself`.
@Test func theEraserLeavesNothingSmallerThanItself() {
    let across: [PathCommand] = [.moveTo(0, 0), .lineTo(30, 0)], down: [PathCommand] = [.moveTo(0, 0), .lineTo(0, 30)]
    #expect(erase(across, (4, -2, 8, 2)) == [[.moveTo(8, 0), .lineTo(30, 0)]])
    #expect(erase(down, (-2, 4, 2, 8)) == [[.moveTo(0, 8), .lineTo(0, 30)]])
    #expect(erase(across, (4.5, -2, 8.5, 2)) == [[.moveTo(0, 0), .lineTo(4.5, 0)], [.moveTo(8.5, 0), .lineTo(30, 0)]])
    #expect(erase(down, (-2, 4.5, 2, 8.5)) == [[.moveTo(0, 0), .lineTo(0, 4.5)], [.moveTo(0, 8.5), .lineTo(0, 30)]])
    #expect(erase([.moveTo(30, 0), .lineTo(0, 0)], (4.5, -2, 8.5, 2)) == [[.moveTo(30, 0), .lineTo(8.5, 0)], [.moveTo(4.5, 0), .lineTo(0, 0)]],
            "the size is asked both ways along a line")
    // Two cuts, and the speck between them.
    #expect(erase([.moveTo(0, 20), .lineTo(21, -1), .lineTo(42, 20)], (0, 0, 42, 4)) == [[.moveTo(0, 20), .lineTo(16, 4)], [.moveTo(26, 4), .lineTo(42, 20)]])
    #expect(erase(across, (-2, -2, 32, 2)) == [], "all of it")
}

/// A dot, a move and a close alone, is taken by an eraser over it. Commands that do not begin with a
/// move, and a close alone, are no reason to stop. Twin of Rust `the_eraser_takes_a_dot`.
@Test func theEraserTakesADot() {
    #expect(erase([.moveTo(5, 5), .closePath], (3, 3, 7, 7)) == [])
    #expect(erase([.moveTo(9, 9), .closePath], (3, 3, 7, 7)) == nil)
    #expect(erase([.closePath], (3, 3, 7, 7)) == nil)
    let curve = PathCommand.curveTo(x1: -1, y1: 1, x2: -3, y2: 3, x: -5, y: 5)
    for first in [.lineTo(-5, 5), curve] {
        #expect(erase([first, .lineTo(15, 5)], (3, 3, 7, 7)) == [[.moveTo(-5, 5), .lineTo(3, 5)], [.moveTo(7, 5), .lineTo(15, 5)]])
    }
}

// MARK: - Path ↔ PolygonSet adapters

@Test func pathToPolygonSetSingleSquare() {
    let cmds: [PathCommand] = [
        .moveTo(0, 0),
        .lineTo(10, 0),
        .lineTo(10, 10),
        .lineTo(0, 10),
        .closePath,
    ]
    let ps = pathToPolygonSet(cmds)
    #expect(ps.count == 1)
    #expect(ps[0].count == 4)
    #expect(ps[0][0] == (0, 0))
    #expect(ps[0][2] == (10, 10))
}

@Test func pathToPolygonSetMultipleSubpaths() {
    // Two disjoint triangles.
    let cmds: [PathCommand] = [
        .moveTo(0, 0),
        .lineTo(10, 0),
        .lineTo(5, 10),
        .closePath,
        .moveTo(20, 0),
        .lineTo(30, 0),
        .lineTo(25, 10),
        .closePath,
    ]
    let ps = pathToPolygonSet(cmds)
    #expect(ps.count == 2)
    #expect(ps[0].count == 3)
    #expect(ps[1].count == 3)
    #expect(ps[0][0] == (0, 0))
    #expect(ps[1][0] == (20, 0))
}

@Test func polygonSetToPathSingleRing() {
    let ps: BoolPolygonSet = [[(0, 0), (10, 0), (10, 10), (0, 10)]]
    let cmds = polygonSetToPath(ps)
    // 4-vertex ring → MoveTo + 3 LineTo + ClosePath = 5 commands.
    #expect(cmds.count == 5)
    if case .moveTo(let x, let y) = cmds[0] {
        #expect(x == 0 && y == 0)
    } else {
        Issue.record("expected moveTo at index 0")
    }
    if case .closePath = cmds[4] {} else {
        Issue.record("expected closePath at index 4")
    }
}

@Test func polygonSetToPathDropsDegenerateRings() {
    // Two rings: one valid (3 points), one 2-point (degenerate).
    let ps: BoolPolygonSet = [
        [(0, 0), (10, 0), (5, 10)],
        [(20, 0), (30, 0)],
    ]
    let cmds = polygonSetToPath(ps)
    // Only the valid ring emits commands: MoveTo + 2 LineTo + Close.
    #expect(cmds.count == 4)
}

@Test func polygonSetRoundtripThroughPath() {
    let cmds: [PathCommand] = [
        .moveTo(0, 0),
        .lineTo(10, 0),
        .lineTo(10, 10),
        .lineTo(0, 10),
        .closePath,
    ]
    let ps1 = pathToPolygonSet(cmds)
    let cmds2 = polygonSetToPath(ps1)
    let ps2 = pathToPolygonSet(cmds2)
    #expect(ps1.count == ps2.count)
    for i in ps1.indices {
        #expect(ps1[i].count == ps2[i].count)
        for j in ps1[i].indices {
            #expect(ps1[i][j] == ps2[i][j])
        }
    }
}

// MARK: - A path as it is opened

/// What a path opens as is the shared pair's (`foreign_curves.svg` and its twin).
/// An arc past what a number holds is in no file a browser reads. Mirrors the
/// Rust arm.
@Test func anArcPastWhatANumberHoldsIsTheLineToItsEnd() {
    for r in [1e200, 1e308, Double.infinity, Double.nan] {
        for large in [false, true] {
            let arc = PathCommand.arcTo(rx: r, ry: r, rotation: 0, largeArc: large, sweep: true, x: 10, y: 0)
            #expect(plainSegments([.moveTo(0, 0), arc]) == [.moveTo(0, 0), .lineTo(10, 0)], "\(r) \(large)")
        }
    }
}

@Test func pathAnchorOpsCorpus() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(
        contentsOf: root.appendingPathComponent("test_fixtures")
            .appendingPathComponent("algorithms/path_anchor_ops.json")
    )
    let fixture = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])

    func num(_ d: [String: Any], _ k: String) throws -> Double {
        if let v = d[k] as? Double { return v }
        if let v = d[k] as? Int { return Double(v) }
        throw NSError(domain: "PathOpsTests", code: 1)
    }

    func cmdFromJson(_ c: [String: Any]) throws -> PathCommand {
        let op = try #require(c["op"] as? String)
        switch op {
        case "M": return .moveTo(try num(c, "x"), try num(c, "y"))
        case "L": return .lineTo(try num(c, "x"), try num(c, "y"))
        case "C": return .curveTo(
            x1: try num(c, "x1"), y1: try num(c, "y1"),
            x2: try num(c, "x2"), y2: try num(c, "y2"),
            x: try num(c, "x"), y: try num(c, "y")
        )
        case "Q": return .quadTo(
            x1: try num(c, "x1"), y1: try num(c, "y1"),
            x: try num(c, "x"), y: try num(c, "y")
        )
        case "Z": return .closePath
        default: throw NSError(domain: "PathOpsTests", code: 2)
        }
    }

    func assertCmdsClose(_ got: [PathCommand], _ want: [PathCommand], _ label: String, tol: Double) {
        #expect(got.count == want.count, "\(label): count \(got.count) != \(want.count)")
        for (i, (g, w)) in zip(got, want).enumerated() {
            switch (g, w) {
            case (.moveTo(let gx, let gy), .moveTo(let wx, let wy)),
                 (.lineTo(let gx, let gy), .lineTo(let wx, let wy)):
                #expect(abs(gx - wx) < tol && abs(gy - wy) < tol, "\(label)[\(i)]: \(g) != \(w)")
            case (.quadTo(let gx1, let gy1, let gx, let gy),
                  .quadTo(let wx1, let wy1, let wx, let wy)):
                #expect(
                    abs(gx1 - wx1) < tol && abs(gy1 - wy1) < tol
                        && abs(gx - wx) < tol && abs(gy - wy) < tol,
                    "\(label)[\(i)]: \(g) != \(w)"
                )
            case (.curveTo(let gx1, let gy1, let gx2, let gy2, let gx, let gy),
                  .curveTo(let wx1, let wy1, let wx2, let wy2, let wx, let wy)):
                #expect(
                    abs(gx1 - wx1) < tol && abs(gy1 - wy1) < tol
                        && abs(gx2 - wx2) < tol && abs(gy2 - wy2) < tol
                        && abs(gx - wx) < tol && abs(gy - wy) < tol,
                    "\(label)[\(i)]: \(g) != \(w)"
                )
            case (.closePath, .closePath):
                break
            default:
                Issue.record("\(label)[\(i)]: \(g) != \(w)")
            }
        }
    }

    let deleteCases = try #require(fixture["delete_cases"] as? [[String: Any]])
    for c in deleteCases {
        let name = try #require(c["name"] as? String)
        let rawCmds = try #require(c["commands"] as? [[String: Any]])
        let cmds = try rawCmds.map(cmdFromJson)
        let anchorIdx = try #require(c["anchor_idx"] as? Int)
        let got = deleteAnchorFromPath(cmds, anchorIdx)
        if c["expect"] is NSNull {
            #expect(got == nil, "\(name): expected nil")
        } else {
            let gotCmds = try #require(got, "\(name): unexpectedly returned nil")
            let rawWant = try #require(c["expect"] as? [[String: Any]])
            let want = try rawWant.map(cmdFromJson)
            assertCmdsClose(gotCmds, want, name, tol: 1e-6)
        }
    }

    let insertCases = try #require(fixture["closest_and_insert_cases"] as? [[String: Any]])
    for c in insertCases {
        let name = try #require(c["name"] as? String)
        let rawCmds = try #require(c["commands"] as? [[String: Any]])
        let cmds = try rawCmds.map(cmdFromJson)
        let click = try #require(c["click"] as? [Double])
        let hit = try #require(closestSegmentAndT(cmds, click[0], click[1]), "\(name): nil hit")
        let wantSeg = try #require(c["expect_seg_idx"] as? Int)
        let wantT = try #require(c["expect_t"] as? Double)
        #expect(hit.0 == wantSeg, "\(name): seg_idx")
        #expect(abs(hit.1 - wantT) < 1e-4, "\(name): t=\(hit.1), expected \(wantT)")
        let ins = insertPointInPath(cmds, hit.0, hit.1)
        let wantFirst = try #require(c["expect_first_new_idx"] as? Int)
        #expect(ins.firstNewIdx == wantFirst, "\(name): firstNewIdx")
        let wa = try #require(c["expect_anchor"] as? [Double])
        #expect(abs(ins.anchorX - wa[0]) < 1e-2 && abs(ins.anchorY - wa[1]) < 1e-2, "\(name): anchor")
        let rawWant = try #require(c["expect_commands"] as? [[String: Any]])
        let want = try rawWant.map(cmdFromJson)
        assertCmdsClose(ins.commands, want, name, tol: 1e-2)
    }
}
