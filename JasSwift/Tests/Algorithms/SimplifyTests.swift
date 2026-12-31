import Testing
import Foundation
@testable import JasLib

// Mirrors the simplify test suite in jas_dioxus/src/algorithms/simplify.rs.

private func isMoveTo(_ c: PathCommand) -> Bool { if case .moveTo = c { return true }; return false }
private func isLineTo(_ c: PathCommand) -> Bool { if case .lineTo = c { return true }; return false }
private func isCurveTo(_ c: PathCommand) -> Bool { if case .curveTo = c { return true }; return false }
private func isClosePath(_ c: PathCommand) -> Bool { if case .closePath = c { return true }; return false }

// MARK: - simplifyPolyline edge cases

@Test func simplifyEmptyInputReturnsEmpty() {
    #expect(simplifyPolyline([], precision: 0.5, closed: true).isEmpty)
}

@Test func simplifyTwoPointsEmitsLineTo() {
    let out = simplifyPolyline([(0.0, 0.0), (10.0, 0.0)], precision: 0.5, closed: false)
    #expect(out.count == 2)
    #expect(isMoveTo(out[0]))
    #expect(isLineTo(out[1]))
}

// MARK: - detectCorners

@Test func detectCornersOnSquare() {
    // Closed unit square — every vertex is a 90 degree corner.
    let sq: [(Double, Double)] = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]
    let corners = detectCorners(sq, angleThreshold: defaultCornerAngle, closed: true)
    #expect(corners == [0, 1, 2, 3])
}

@Test func detectCornersOnCollinearPoints() {
    // Collinear points should not yield corners.
    let line: [(Double, Double)] = (0..<10).map { (Double($0), 0.0) }
    let corners = detectCorners(line, angleThreshold: defaultCornerAngle, closed: false)
    #expect(corners.isEmpty, "got unexpected corners on a straight line: \(corners)")
}

@Test func detectCornersBelowThresholdIsSmooth() {
    // 25-degree turn — below the 30-degree threshold, no corner.
    let angle = 25.0 * (Double.pi / 180)
    let pts: [(Double, Double)] = [
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0 + 10.0 * cos(angle), 10.0 * sin(angle)),
    ]
    let corners = detectCorners(pts, angleThreshold: defaultCornerAngle, closed: false)
    #expect(corners.isEmpty, "25 degree turn should not be a corner, got \(corners)")
}

@Test func detectCornersAboveThresholdIsCorner() {
    // 45-degree turn — above the 30-degree threshold, marked.
    let angle = 45.0 * (Double.pi / 180)
    let pts: [(Double, Double)] = [
        (0.0, 0.0),
        (10.0, 0.0),
        (10.0 + 10.0 * cos(angle), 10.0 * sin(angle)),
    ]
    let corners = detectCorners(pts, angleThreshold: defaultCornerAngle, closed: false)
    #expect(corners == [1])
}

@Test func openPolylineEndpointsAreNotCorners() {
    // Three collinear points — endpoints at index 0 and 2 must not be
    // reported as corners, only vertex 1 could (and it shouldn't here
    // because it's collinear).
    let pts: [(Double, Double)] = [(0.0, 0.0), (5.0, 0.0), (10.0, 0.0)]
    let corners = detectCorners(pts, angleThreshold: defaultCornerAngle, closed: false)
    #expect(corners.isEmpty, "got \(corners)")
}

// MARK: - simplifyPolyline shape fitting

@Test func simplifySquareKeepsLines() {
    // Closed square — every edge is straight, so the output should be
    // 4 LineTo + ClosePath after the initial MoveTo. No CurveTo.
    let sq: [(Double, Double)] = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]
    let out = simplifyPolyline(sq, precision: 0.5, closed: true)
    let curveCount = out.filter(isCurveTo).count
    let lineCount = out.filter(isLineTo).count
    #expect(curveCount == 0, "square should fit with no curves")
    #expect(lineCount == 4, "square should fit as 4 LineTo segments")
    #expect(out.last.map(isClosePath) == true)
}

@Test func simplifyCircleRecoversCurves() {
    // 32-segment regular circle sampling — should fit as Bezier curves
    // with no corners and no LineTo.
    let n = 32
    let r = 50.0
    let pts: [(Double, Double)] = (0..<n).map { i in
        let t = 2.0 * Double.pi * Double(i) / Double(n)
        return (r * cos(t), r * sin(t))
    }
    let out = simplifyPolyline(pts, precision: 0.5, closed: true)
    let curveCount = out.filter(isCurveTo).count
    let lineCount = out.filter(isLineTo).count
    #expect(curveCount > 0, "circle sampling should fit at least one CurveTo")
    #expect(lineCount == 0, "circle sampling should not produce LineTo")
    #expect(out.last.map(isClosePath) == true)
}

// MARK: - simplifyPath (EDITING.md, *Simplify*)

@Test func simplifyRedrawsTheStraightStretchesOfAPathAndNoCurve() {
    // All points of the run are ends or corners.
    #expect(simplifyPath([.moveTo(0, 0), .curveTo(x1: 10, y1: 0, x2: 20, y2: 10, x: 20, y: 20), .lineTo(20, 40), .lineTo(0, 40), .closePath],
                         precision: 0.5) == nil)

    let first = PathCommand.curveTo(x1: 30, y1: 0, x2: 40, y2: 10, x: 40, y: 20)
    var d: [PathCommand] = [.moveTo(0, 0), .lineTo(10, 0.1), .lineTo(20, 0), first, .lineTo(40, 30), .lineTo(40, 50)]
    var new = simplifyPath(d, precision: 0.5) ?? []
    #expect(new.count == 4 && new[0] == d[0] && new[2] == first, "\(new)")
    #expect(new[1].endpoint.map { $0 == (20, 0) } == true && isCurveTo(new[1]), "\(new)")
    guard case .curveTo(let x1, let y1, let x2, let y2, let x, let y) = new[3] else { Issue.record("\(new)"); return }
    for (got, want) in [(x1, 40.0), (y1, 30), (x2, 40), (y2, 40), (x, 40), (y, 50)] { #expect(abs(got - want) < 1e-6, "\(new)") }

    // The square with one more point in its first side, then once more.
    d = [.moveTo(0, 0), .lineTo(5, 0), .lineTo(10, 0), .lineTo(10, 10), .lineTo(0, 10), .closePath]
    new = simplifyPath(d, precision: 0.5) ?? []
    #expect(new.prefix(2).contains(where: isCurveTo) && new.last.map(isClosePath) == true, "\(new)")
    #expect(simplifyPath(new, precision: 0.5) == nil, "a second Simplify does nothing")
    // The square that repeats its first point stays as it is.
    #expect(simplifyPath([.moveTo(0, 0), .lineTo(10, 0), .lineTo(10, 10), .lineTo(0, 10), .lineTo(0, 0), .closePath], precision: 0.5) == nil)
}

@Test func threePointsInOneLineMakeNoSpike() {
    let new = simplifyPath([.moveTo(0, 0), .lineTo(5, 18.5), .lineTo(5.5, 20.35)], precision: 0.5) ?? []
    guard new.count == 2, case .curveTo(let x1, let y1, let x2, let y2, _, _) = new[1] else { Issue.record("\(new)"); return }
    for (got, want) in [(x1, 5.5 / 3), (y1, 20.35 / 3), (x2, 11.0 / 3), (y2, 40.7 / 3)] { #expect(abs(got - want) < 1e-6, "\(new)") }
}

@Test func simplifyKeepsEveryPieceAndAZBetweenThem() {
    let square: [PathCommand] = [.moveTo(50, 0), .lineTo(60, 0), .lineTo(60, 10), .closePath]
    let round = (0..<32).map { i -> PathCommand in
        let a = Double(i) / 32 * 2 * Double.pi
        return i == 0 ? .moveTo(20 * cos(a), 20 * sin(a)) : .lineTo(20 * cos(a), 20 * sin(a))
    } + [.closePath]
    // A lone `M`, the round one, one more `M` with only a `Z`, the square.
    let lone: [PathCommand] = [.moveTo(7, 7)], empty: [PathCommand] = [.moveTo(8, 8), .closePath]
    let new = simplifyPath(lone + round + empty + square, precision: 0.5) ?? []
    #expect(new.first == lone[0] && Array(new.suffix(6)) == empty + square, "\(new)")
    #expect((2...8).contains(new.filter(isCurveTo).count), "\(new)")
}
