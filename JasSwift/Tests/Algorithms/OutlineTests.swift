import Foundation
import Testing
@testable import JasLib

// Tests of `Outline.swift` and `OutlineTidy.swift`: twins of those in the Rust
// app's `outline.rs` and `outline_tidy.rs`.

/// The quarter of a disc about the origin from the top to the right.
private func quarter(_ r: Double) -> OutlineSide {
    let k = quarterHandle
    return .curve((0, -r), (k * r, -r), (r, -k * r), (r, 0))
}

@Test func aPartOfASideLiesOnItAndAWholeOneKeepsItsNumbers() {
    let q = quarter(40)
    #expect(q.part(0, 1) == q)
    let p = q.part(0.2, 0.7)
    for i in 0...10 {
        let t = Double(i) / 10
        #expect(ptDist(p.at(t), q.at(0.2 + 0.5 * t)) < 1e-12, "\(t)")
    }
    #expect(q.part(0.7, 0.2) == p.reversed())
}

@Test func twoDiscsCrossWhereThePageSays() {
    // BOOLEAN.md: radius 40 about 100,100 and 150,100, crossing 125,68.773145.
    let k = quarterHandle
    let left = quarter(40).mapped(.translate(100, 100))
    let right = OutlineSide.curve((-40, 0), (-40, -40 * k), (-40 * k, -40), (0, -40)).mapped(.translate(150, 100))
    let c = sideCrossings(left, right, 0.47)
    #expect(c.count == 1)
    let p = left.at(c[0].0)
    #expect(ptDist(p, (125, 68.773145)) < 1e-6, "\(p)")
    #expect(ptDist(p, right.at(c[0].1)) < 1e-12)
    let h = left.part(0, c[0].0).h!
    #expect(ptDist(h.0, (109.459467, 60)) < 1e-6 && ptDist(h.1, (118.152010, 63.283592)) < 1e-6)
}

@Test func sidesThatEndApartCrossAnOddNumberOfTimes() {
    // A wave across a straight side, by many angles.
    for i in 0..<200 {
        let a = Double(i) * 0.031
        let turn = Transform(a: cos(a), b: sin(a), c: -sin(a), d: cos(a), e: 3, f: 1)
        let wave = OutlineSide.curve((-10, -1), (0, 30), (0, -30), (10, 1)).mapped(turn)
        let line = OutlineSide.line((-12, 0), (12, 0)).mapped(turn)
        #expect(sideCrossings(wave, line, 0.47).count == 3, "\(i)")
    }
}

@Test func aLoopFindsItself() {
    let l = OutlineSide.curve((0, 0), (30, 20), (-10, 20), (20, 0))
    let (t, u) = l.crossesItself()!
    #expect(ptDist(l.at(t), l.at(u)) < 1e-12)
    #expect(quarter(5).crossesItself() == nil)
}

@Test func theNearestPlaceIsFoundEachTimeASideComesBy() {
    // An arch that comes down to 0,0 and to 0.02,0 again.
    let s = OutlineSide.curve((0, 0), (0, 40), (0.02, 40), (0.02, 0))
    #expect(s.nearest((0.01, 5), 0.05).count == 2)
    #expect(s.isNear((0.01, 5), 0.05) && !s.isNear((0.5, 5), 0.05))
    let (t, d) = quarter(40).nearestOfAll((0, 0))
    #expect(abs(d - 40) < 0.02 && (0.0...1.0).contains(t))
}

@Test func aRayCountsADiscOnceAndAHoleBack() {
    func ring(_ r: Double) -> OutlineRing {
        let turn = Transform(a: 0, b: 1, c: -1, d: 0, e: 0, f: 0)
        var ring = [quarter(r)]
        for i in 0..<3 { ring.append(ring[i].mapped(turn)) }
        return ring
    }
    let set = [ring(10), ring(4)]
    for down in [false, true] {
        #expect(abs(ringWinding(set, (1, 0.5), down: down)) == 2)
        #expect(abs(ringWinding(set, (6, 0), down: down)) == 1)
        #expect(ringWinding(set, (6, 0), down: down) == ringWinding([set[0]], (1, 0.5), down: down))
        #expect(ringWinding(set, (0, -10.5), down: down) == 0)
    }
    #expect(abs(abs(outlineRingArea(set[0])) - Double.pi * 100) < 0.1)
}

/// At a corner of the Pen both handles lie on the anchors, and the curve stands
/// still there. By rounding it seemed to turn just before its end.
@Test func aSideOfThePenDoesNotFoldAtItsEnds() {
    for i in 0..<2000 {
        let a: Pt = (15, 137), b: Pt = (Double(i) * 0.7 - 300, 198 + Double(i % 37))
        #expect(OutlineSide.curve(a, a, b, b).folds().isEmpty, "\(b)")
    }
    // One that does go past its end and back folds once.
    #expect(OutlineSide.curve((0, 0), (0, 0), (30, 40), (15, 20)).folds().count == 1)
    // One that turns twice, each time level with its other end.
    #expect(OutlineSide.curve((0, 0), (300, 0), (-200, 0), (100, 0)).folds().count == 2)
}

/// Where halving a curve gives the same curve again, the search ends.
@Test func theSearchNearACurveEndsWithHugeNumbers() {
    let (a, b) = (1e17 + 16, 1e17 + 32)
    #expect(!OutlineSide.curve((a, a), (b, a), (b, b), (b, b)).isNear((b, a), 0.01))
}

/// Here the halves are two curves by turns, each a half of the other.
@Test func theSearchNearACurveEndsWhereTwoHalvesTakeTurns() {
    let a = 0x1p56
    let (b, c) = (a + 16, a + 32)
    let s = OutlineSide.curve((a, 0), (b, 0.001), (c, 0), (c, 0))
    #expect(!s.isNear((b, 0), 0.01))
    #expect(s.nearest((b, 0), 0.01).count < 2)
}

/// Numbers whose sum is too large for a number, and what is not a number.
@Test func theSearchNearACurveEndsWithWhatIsNotANumber() {
    for x in [1.7e308, Double.infinity, Double.nan] {
        let s = OutlineSide.curve((-x, 0), (x, x), (x, -x), (x, 0))
        #expect(!s.isNear((3, 0), 0.01), "\(x)")
        #expect(s.nearest((3, 0), 0.01).isEmpty, "\(x)")
    }
}

/// Curves that come back beside themselves: a loop from a place to the same
/// place, and a hairpin whose legs are square to its chord.
@Test func aHairpinAndALoopHaveLittleRoom() {
    let pin = OutlineSide.curve((0, 0), (0, 100), (0.001, 100), (0.001, 0))
    let drop = OutlineSide.curve((0, 0), (0.001, 100), (-0.001, 100), (0, 0))
    // Every leg goes on along the chord, and yet the last comes back.
    let lean = OutlineSide.curve((0, 0), (0.0001, 100), (0.0002, 100), (0.0003, 0))
    for s in [pin, drop, lean] { #expect(s.ownRoom(0.1, 0.015) < 0.01, "\(s)") }
    #expect(OutlineSide.curve((0, -50), (27.6, -50), (50, -27.6), (50, 0)).ownRoom(0.4, 0.015) == 0.015)
}

// MARK: - Idle anchors

private func anchorsLeft(_ points: [Pt]) -> Int { withoutIdle(ringOfPoints(points)).count }

@Test func anAnchorOnAStraightLineIsIdle() {
    let l: [Pt] = [(0, 0), (30, 0), (30, 5), (30, 20), (10, 20), (0, 20)]
    let out = withoutIdle(ringOfPoints(l)).map(\.a)
    #expect(out.elementsEqual([(0, 0), (30, 0), (30, 20), (0, 20)] as [Pt], by: ==), "\(out)")
    #expect(anchorsLeft([(0, 0), (5, 0.0005), (10, 0), (10, 10), (0, 10)]) == 4)
    #expect(anchorsLeft([(0, 0), (5, 0.002), (10, 0), (10, 10), (0, 10)]) == 5)
    // Back over the line is no point between its neighbours.
    #expect(anchorsLeft([(0, 0), (15, 0), (10, 0), (10, 10), (0, 10)]) == 5)
}

@Test func idleOnesInARowGoTogetherOrStay() {
    // Each of the three is near the line of its neighbours, but not all are
    // near the line from end to end.
    #expect(anchorsLeft([(0, 0), (10, 0.0018), (20, 0.0027), (30, 0.0018), (40, 0), (40, 9), (0, 9)]) == 7)
    #expect(anchorsLeft([(0, 0), (10, 0.0004), (20, 0.0006), (30, 0.0004), (40, 0), (40, 9), (0, 9)]) == 4)
}

@Test func aCurveCutAtTwoPlacesIsWholeAgain() {
    let c = OutlineSide.curve((0, 0), (10, 30), (40, 30), (60, 0))
    let cut = [c.part(0, 0.2), c.part(0.2, 0.7), c.part(0.7, 1)]
    let ring = withoutIdle(cut + [.line(c.b, c.a)])
    #expect(ring.count == 2)
    let h = ring[0].h!
    #expect(ptDist(h.0, (10, 30)) < 1e-9 && ptDist(h.1, (40, 30)) < 1e-9, "\(h)")
    #expect(openWithoutIdle(cut).count == 1)
    // A handle that has no length says nothing about the curve.
    #expect(openWithoutIdle([.curve((0, 0), (1, 5), (9, 9), (9, 9)), .curve((9, 9), (12, 9), (15, 5), (15, 0))]).count == 2)
    // Between a straight side and a curve an anchor is never idle.
    #expect(openWithoutIdle([.line((-10, 0), (0, 0)), .curve((0, 0), (1, 0), (2, 0), (3, 0))]).count == 2)
}

@Test func neverBelowThreeAndACircleKeepsItsFour() {
    #expect(anchorsLeft([(0, 0), (10, 0), (10, 0.0004), (5, 0.0004)]) == 4)
    #expect(withoutIdle(outlineDisc(0, 0, 50, 50).rings[0]).count == 4)
}
