import Foundation
import Testing
@testable import JasLib

// Tests of `LineCut.swift`: twins of those in the Rust app's `line_cut.rs`.

private func disc(_ cx: Double, _ cy: Double, _ r: Double) -> [Outline] { [outlineDisc(cx, cy, r, r)] }
private func rect(_ x: Double, _ y: Double, _ w: Double, _ h: Double) -> [Outline] { [outlineRect(x, y, w, h)] }
private func open(_ points: [Pt]) -> [LinePiece] {
    [LinePiece(sides: zip(points, points.dropFirst()).map { .line($0, $1) }, closed: false)]
}
private func closed(_ points: [Pt]) -> [LinePiece] { [LinePiece(sides: ringOfPoints(points), closed: true)] }

private func left(_ line: [LinePiece], _ shapes: [[Outline]], _ keep: ([LineCover]) -> Bool) -> LineLeft {
    keptOfLine(line, lineStretches(line, shapes), keep)
}
private func less(_ c: [LineCover]) -> Bool { c[0] != .inside }
private func within(_ c: [LineCover]) -> Bool { c[0] != .outside }

/// The two ends of each stretch that is left.
private func ends(_ line: [LinePiece], _ shapes: [[Outline]], _ keep: ([LineCover]) -> Bool) -> [(Pt, Pt)] {
    left(line, shapes, keep).stretches.map { i, a, b in
        let s = sidesBetween(line[i], a, b)
        return (s[0].a, s[s.count - 1].b)
    }
}
private func same(_ got: [(Pt, Pt)], _ want: [(Pt, Pt)]) -> Bool {
    got.count == want.count && zip(got, want).allSatisfy { ptDist($0.0, $1.0) < 1e-6 && ptDist($0.1, $1.1) < 1e-6 }
}

@Test func aLineLessADiscAndWithinIt() {
    let l = open([(0, 50), (100, 50)]), d = [disc(50, 50, 20)]
    #expect(same(ends(l, d, less), [((0, 50), (30, 50)), ((70, 50), (100, 50))]))
    #expect(same(ends(l, d, within), [((30, 50), (70, 50))]))
}

@Test func aCurveLessADiscIsTwoPartsOfIt() {
    let line = [LinePiece(sides: [.curve((0, 60), (30, 0), (70, 120), (100, 60))], closed: false)]
    let parts = left(line, [disc(50, 50, 20)], less).stretches.flatMap { sidesBetween(line[$0.0], $0.1, $0.2) }
    let want: [OutlineSide] = [
        .curve((0, 60), (9.391821, 41.216359), (19.763711, 40.073976), (30.502029, 45.527284)),
        .curve((59.283656, 67.719379), (73.619953, 78.901546), (87.656440, 84.687119), (100, 60)),
    ]
    #expect(parts.count == 2)
    for (p, w) in zip(parts, want) {
        for (p, w) in [(p.a, w.a), (p.h!.0, w.h!.0), (p.h!.1, w.h!.1), (p.b, w.b)] {
            #expect(ptDist(p, w) < 2e-6, "\(p) is not \(w)")
        }
    }
}

@Test func aStretchAlongAnOutlineStays() {
    let r = [rect(0, 0, 10, 10)]
    var l = open([(-5, 0), (15, 0)])
    #expect(same(ends(l, r, less), [((-5, 0), (15, 0))]))
    #expect(same(ends(l, r, within), [((0, 0), (10, 0))]))
    // A little beside it is the same, further off it is not.
    l = open([(-5, 0.005), (15, 0.005)])
    #expect(same(ends(l, r, less), [((-5, 0.005), (15, 0.005))]))
    l = open([(-5, 0.02), (15, 0.02)])
    #expect(same(ends(l, r, less), [((-5, 0.02), (0, 0.02)), ((10, 0.02), (15, 0.02))]))
}

@Test func aLineThatTouchesIsNotCut() {
    let r = [rect(0, 0, 10, 10)], d = [disc(50, 50, 20)]
    // Through a corner, along a disc's top, and just into it.
    func whole(_ l: [LinePiece], _ s: [[Outline]]) -> Bool { left(l, s, less).isWhole(l) }
    #expect(whole(open([(-5, 5), (5, -5)]), r))
    #expect(whole(open([(0, 30), (100, 30)]), d))
    #expect(whole(open([(0, 30.005), (100, 30.005)]), d))
    #expect(!whole(open([(0, 30.02), (100, 30.02)]), d))
    // The table's line whose end lies just inside.
    #expect(whole(open([(-5, 5), (0.005, 5)]), r))
    #expect(same(ends(open([(-5, 5), (0.02, 5)]), r, less), [((-5, 5), (0, 5))]))
    // One that only reaches the side from within is cropped to all of it.
    let l = open([(0, 5), (7, 5)])
    #expect(left(l, r, within).isWhole(l))
    #expect(left(l, r, less).stretches.isEmpty)
}

@Test func aClosedPieceGoesOnOverItsBeginning() {
    // A square whose right side is bitten.
    let l = closed([(0, 0), (20, 0), (20, 20), (0, 20)])
    let bitten = left(l, [disc(20, 10, 5)], less)
    #expect(bitten.stretches.count == 1)
    let (i, a, b) = bitten.stretches[0]
    let corners = sidesBetween(l[i], a, b).map(\.a)
    #expect(corners.count == 5 && corners.contains { $0 == (0, 0) }, "\(corners)")
    // Bitten at its beginning it does not.
    #expect(left(l, [disc(0, 0, 5)], less).stretches.count == 1)
    // Beside it the piece is whole and closed.
    #expect(left(l, [disc(50, 10, 5)], less).isWhole(l))
    // Closed all in one: a disc as a line in a larger one, and beside it.
    let d = [LinePiece(sides: disc(0, 0, 5)[0].rings[0], closed: true)]
    #expect(left(d, [disc(0, 0, 9)], within).isWhole(d))
    #expect(left(d, [disc(0, 0, 9)], less).stretches.isEmpty)
    #expect(left(d, [disc(0, 0, 5)], less).isWhole(d))
}

@Test func twoShapesSideBySideCoverALineWithoutAGap() {
    let l = open([(-5, 5), (25, 5)])
    func none(_ c: [LineCover]) -> Bool { !c.contains(.inside) }
    #expect(same(ends(l, [rect(0, 0, 10, 10), rect(10, 0, 10, 10)], none), [((-5, 5), (0, 5)), ((20, 5), (25, 5))]))
    // A gap of 0.005 between them is none either.
    #expect(ends(l, [rect(0, 0, 10, 10), rect(10.005, 0, 10, 10)], none).count == 2)
    #expect(ends(l, [rect(0, 0, 10, 10), rect(10.02, 0, 10, 10)], none).count == 3)
}

@Test func aLengthAlongACurve() {
    let q = disc(0, 0, 10)[0].rings[0][0]
    #expect(abs(sideLength(q, 0, 1) - 15.7) < 0.02)
    #expect(abs(sideLength(q, 0, 0.3) + sideLength(q, 0.3, 1) - sideLength(q, 0, 1)) < 1e-9)
}
