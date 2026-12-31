import Foundation
import Testing
@testable import JasLib

// Tests of `OutlineBoolean.swift`: the examples of BOOLEAN.md with their
// numbers. Twins of those in the Rust app's `outline_boolean_tests.rs`, which
// also holds random shapes against the page's rules.

private func any(_ c: [Bool]) -> Bool { c.contains(true) }
private func all(_ c: [Bool]) -> Bool { !c.contains(false) }
/// The first less the last.
private func less(_ c: [Bool]) -> Bool { c[0] && !c[c.count - 1] }

private func region(_ ops: [Outline], _ keep: ([Bool]) -> Bool, _ whose: WhoseAnchors = .all) -> ResultRegion {
    outlineRegion(ops.map { [$0] }, keep, whose)
}
private func union(_ ops: [Outline]) -> ResultRegion { region(ops, any) }
private func polygon(_ points: [Pt]) -> Outline { Outline(points: points, rule: .nonzero) }
private func anchors(_ r: ResultRegion) -> [[Pt]] { r.rings.map { $0.map(\.side.a) } }
private func anchorCount(_ r: ResultRegion) -> [Int] { r.rings.map(\.count).sorted() }

/// The rings hold these anchors, wherever they begin and whichever way they go.
private func hasRings(_ r: ResultRegion, _ want: [[Pt]]) -> Bool {
    func same(_ a: [Pt], _ b: [Pt]) -> Bool {
        let n = a.count
        return n == b.count && (0..<n).contains { k in
            (0..<n).allSatisfy { ptDist(a[($0 + k) % n], b[$0]) < 1e-5 }
                || (0..<n).allSatisfy { ptDist(a[(n + k - $0) % n], b[$0]) < 1e-5 }
        }
    }
    let got = anchors(r)
    return got.count == want.count && want.allSatisfy { w in got.contains { same($0, w) } }
}
private func equal(_ a: [[Pt]], _ b: [[Pt]]) -> Bool {
    a.count == b.count && zip(a, b).allSatisfy { $0.elementsEqual($1, by: ==) }
}

@Test func twoDiscsUnitedAreOneRingOfEightCurves() {
    let r = union([outlineDisc(100, 100, 40, 40), outlineDisc(150, 100, 40, 40)])
    #expect(hasRings(r, [[(100, 60), (125, 68.773145), (150, 60), (190, 100),
                          (150, 140), (125, 131.226855), (100, 140), (60, 100)]]), "\(anchors(r))")
    let sides = r.rings[0].map(\.side)
    let cut = (sides + sides.map { $0.reversed() }).first { ptDist($0.a, (100, 60)) < 1e-9 && $0.b.0 > 100 }
    let h = cut!.h!
    #expect(ptDist(h.0, (109.459467, 60)) < 1e-6 && ptDist(h.1, (118.152010, 63.283592)) < 1e-6)
}

@Test func theCrossingOfTwoDiscsUnderAThirdIsNoAnchor() {
    let r = union([outlineDisc(0, 0, 40, 40), outlineDisc(50, 0, 40, 40), outlineDisc(25, 31, 20, 20)])
    #expect(anchors(r).joined().allSatisfy { ptDist($0, (25, 31.226855)) > 1 })
    #expect(r.rings.count == 1)
}

@Test func outlinesThatRunTogether() {
    let ten = outlineRect(0, 0, 10, 10)
    var r = union([ten, outlineRect(10, 0, 10, 10)])
    #expect(hasRings(r, [[(0, 0), (10, 0), (20, 0), (20, 10), (10, 10), (0, 10)]]), "\(anchors(r))")
    r = union([ten, outlineRect(5, 0, 15, 5)])
    #expect(hasRings(r, [[(0, 0), (5, 0), (10, 0), (20, 0), (20, 5), (10, 5), (10, 10), (0, 10)]]), "\(anchors(r))")
    r = region([ten, outlineRect(10, 2, 10, 6)], less, .one(0))
    #expect(hasRings(r, [[(0, 0), (10, 0), (10, 10), (0, 10)]]), "\(anchors(r))")
    // The cut's line is not the first one's own: the anchors of the others stay.
    r = region([outlineRect(0, 0, 30, 30), outlineRect(10, 10, 5, 5), outlineRect(10, 10, 10, 10)], less, .one(0))
    #expect(anchorCount(r) == [4, 6])
}

@Test func aTouchedSideStaysWhole() {
    let r = region([outlineRect(0, -10, 60, 20), outlineDisc(20, 0, 20, 20)], less, .one(0))
    #expect(anchorCount(r) == [5, 5])
    let left: [Pt] = [(0, -10), (2.675644, -10), (0, 0), (2.675644, 10), (0, 10)]
    let right = anchors(r).first { $0.contains { $0 == (60, 10) } }!
    #expect(hasRings(r, [left, right]), "\(anchors(r))")
}

@Test func theTableOfNearness() {
    let a = outlineRect(0, 0, 10, 10)
    func beside(_ x: Double) -> Outline { outlineRect(x, 0, 10, 10) }
    // A gap.
    #expect(hasRings(union([a, beside(10.005)]), [[(0, 0), (10, 0), (20.005, 0), (20.005, 10), (10, 10), (0, 10)]]))
    #expect(anchorCount(union([a, beside(10.02)])) == [4, 4])
    // An overlap.
    #expect(region([a, beside(9.995)], all).isEmpty)
    #expect(hasRings(region([a, beside(9.98)], all), [[(9.98, 0), (10, 0), (10, 10), (9.98, 10)]]))
    // Two curves.
    func discs(_ x: Double) -> ResultRegion { union([outlineDisc(0, 0, 50, 50), outlineDisc(x, 0, 50, 50)]) }
    let near = discs(99.995)
    #expect(!near.isLeaf(0, 0, outlineDisc(0, 0, 50, 50)))
    #expect(hasRings(near, [[(0, -50), (50, 0), (0, 50), (-50, 0)],
                            [(99.995, -50), (149.995, 0), (99.995, 50), (49.995, 0)]]), "\(anchors(near))")
    #expect(hasRings(discs(99.98), [[(0, -50), (49.99, -1.010107), (99.98, -50), (149.98, 0),
                                     (99.98, 50), (49.99, 1.010107), (0, 50), (-50, 0)]]))
    // A corner on a side.
    func corner(_ x: Double) -> ResultRegion { union([a, polygon([(x, 5), (15, 0), (20, 5), (15, 10)])]) }
    #expect(hasRings(corner(9.995), [[(0, 0), (10, 0), (10, 10), (0, 10)], [(9.995, 5), (15, 0), (20, 5), (15, 10)]]))
    let r = corner(9.98)
    #expect(anchorCount(r) == [9])
    for p in [(10, 4.98008), (10, 5.01992)] as [Pt] {
        #expect(anchors(r)[0].contains { ptDist($0, p) < 1e-5 }, "\(p)")
    }
    // A crossing beside an anchor.
    func slant(_ x: Double) -> ResultRegion { union([a, polygon([(x + 5, -5), (x - 5, 5), (20, 5)])]) }
    #expect(hasRings(slant(9.995), [[(0, 0), (10, 0), (14.995, -5), (20, 5), (10, 5), (10, 10), (0, 10)]]))
    #expect(hasRings(slant(9.98), [[(0, 0), (9.98, 0), (14.98, -5), (20, 5), (10, 5), (10, 10), (0, 10)]]))
    // A thin rest.
    func rest(_ x: Double) -> ResultRegion { region([a, outlineRect(-5, -5, x + 5, 20)], less, .one(0)) }
    #expect(rest(9.995).isEmpty)
    #expect(hasRings(rest(9.98), [[(9.98, 0), (10, 0), (10, 10), (9.98, 10)]]))
}

@Test func aQuarterDiscOnADiscLeavesItsAnchor() {
    let quarter = Outline.nonZero([[
        .line((0, 0), (50, 0)),
        .curve((50, 0), (50, 13.807119), (44.403559, 26.307119), (35.355339, 35.355339)),
        .curve((35.355339, 35.355339), (26.307119, 44.403559), (13.807119, 50), (0, 50)),
        .line((0, 50), (0, 0)),
    ]])
    let r = union([outlineDisc(0, 0, 50, 50), quarter])
    #expect(hasRings(r, [[(0, -50), (50, 0), (35.355339, 35.355339), (0, 50), (-50, 0)]]), "\(anchors(r))")
}

@Test func aCurveThatCrossesItselfHasAnAnchorThere() {
    let loop = Outline.evenOdd([closedRing([.curve((0, 0), (30, 20), (-10, 20), (20, 0))])])
    #expect(anchorCount(union([loop])).reduce(0, +) == 4)
    // A pentagram by the nonzero rule: ten anchors, none inside.
    let star = polygon((0..<5).map { i in
        let a = Double(i) * 0.8 * Double.pi
        return (50 * cos(a), 50 * sin(a))
    })
    #expect(anchorCount(union([star])) == [10])
}

@Test func neighboursOfOneOutlineStayApart() {
    let points = (0..<5).map { (10 + 0.004 * Double($0), 0.0) } + [(20, 0), (20, 10), (10, 10)]
    #expect(anchorCount(union([polygon(points), outlineRect(15, 5, 20, 20)])) == [7 + 3 + 2])
}

@Test func equalDiscsAreOneOfThem() {
    let d = outlineDisc(3, 4, 5, 5)
    var r = union([d, d])
    #expect(r.isLeaf(0, 0, d) && r.isLeaf(1, 0, d))
    r = union([outlineDisc(3, 4, 2, 2), d])
    #expect(r.isLeaf(1, 0, d) && !r.isLeaf(0, 0, d))
}

@Test func aThinCornerBetweenThreeShapesIsNone() {
    // Two sides part from 0,0 by a hair; a third cuts them 0.006 apart.
    let r = region([polygon([(0, 0), (100, 0), (100, 50), (0, 50)]), polygon([(0, 0), (100, 0.1), (100, 60), (-10, 60)]),
                    polygon([(6, -10), (110, -10), (110, 70), (6, 70)])], { $0[0] && !$0[1] && !$0[2] }, .one(0))
    #expect(r.isEmpty, "\(anchors(r))")
}

/// The examples of *The arithmetic on polygons*, which shapes of straight
/// sides keep: the first point, the way round and the order of the rings.
@Test func straightShapesAreChainedAsBefore() {
    func square(_ x: Double, _ y: Double, _ s: Double) -> Outline { outlineRect(x, y, s, s) }
    #expect(equal(anchors(union([square(0, 0, 10), square(5, 5, 10)])),
                  [[(0, 0), (10, 0), (10, 5), (15, 5), (15, 15), (5, 15), (5, 10), (0, 10)]]))
    #expect(equal(anchors(union([square(0, 0, 10), square(10, 0, 10)])),
                  [[(0, 0), (10, 0), (20, 0), (20, 10), (10, 10), (0, 10)]]))
    #expect(equal(anchors(union([square(0, 0, 10), square(10, 10, 10)])),
                  [[(10, 10), (20, 10), (20, 20), (10, 20)], [(0, 0), (10, 0), (10, 10), (0, 10)]]))
    #expect(equal(anchors(region([square(0, 0, 30), square(10, 10, 10)], less, .one(0))),
                  [[(0, 0), (30, 0), (30, 30), (0, 30)], [(10, 10), (20, 10), (20, 20), (10, 20)]]))
}

/// A round rect whose radius is half its width: where two of its anchors should
/// fall on each other, rounding can leave a side of 1e-15 between them.
@Test func aSideOfAlmostNoLengthBesideACurveDoesNoHarm() {
    let (x, y, w, h, ry) = (17.141, 37.27, 7.383, 50.415, 5.0)
    let rx = w / 2
    let (kx, ky) = (rx * quarterHandle, ry * quarterHandle)
    for gap in [1e-15, 3.6e-15, 1e-13, 1e-11, 1e-9, 1e-7, 1e-5, 1e-3, -3.6e-15, -1e-13, -1e-11, -1e-9, -1e-7, -1e-5, -1e-3] {
        let (l, r) = (x + rx, x + rx + gap)
        let (e, b) = (r + rx, y + h)
        let round = Outline.nonZero([[
            .line((l, y), (r, y)),
            .curve((r, y), (r + kx, y), (e, y + ry - ky), (e, y + ry)),
            .line((e, y + ry), (e, b - ry)),
            .curve((e, b - ry), (e, b - ry + ky), (r + kx, b), (r, b)),
            .line((r, b), (l, b)),
            .curve((l, b), (l - kx, b), (x, b - ry + ky), (x, b - ry)),
            .line((x, b - ry), (x, y + ry)),
            .curve((x, y + ry), (x, y + ry - ky), (l - kx, y), (l, y)),
        ]])
        #expect(outlineHasArea([round]), "gap \(gap)")
        for other in [outlineRect(500, 0, 5, 5), outlineRect(10, 40, 30, 9), outlineRect(15, 30, 30, 9)] {
            let r = withNet([[round], [other]]) { $0.region(any, .all) }
            #expect(r.map { !$0.isEmpty } == true, "gap \(gap)")
        }
        if abs(gap) < 1e-8 {
            #expect(anchorCount(union([round, outlineRect(500, 0, 5, 5)])) == [4, 6], "two anchors in one place are one")
            #expect(union([round, round]).isLeaf(0, 0, round), "gap \(gap)")
        }
    }
}

/// The same shape with something far away: the outline of it alone.
private func beside(_ o: Outline) -> ResultRegion {
    withNet([[o], [outlineRect(500, 0, 5, 5)]]) { $0.region(any, .all) }!
}

@Test func aSideThatStandsStillInItsMiddleHasAnInside() {
    // Both derivatives are 0 at the half: a cusp just where the side is asked.
    let tip = OutlineSide.curve((90, 50), (80, 70), (80, 60), (90, 60))
    #expect(tip.speed(0.5) == (0, 0))
    #expect(anchorCount(beside(.nonZero([[tip, .line((90, 60), (90, 50))]]))) == [2, 4])
}

@Test func aCurveThatRunsBackOverItselfLeavesNoSpur() {
    // From 80,80 out to about 101,80 and back to 0,80, all on one line.
    let back = OutlineSide.curve((80, 80), (120, 80), (120, 80), (0, 80))
    #expect(back.folds().count == 1)
    let r = beside(.nonZero([[back, .line((0, 80), (40, 10)), .line((40, 10), (80, 80))]]))
    #expect(anchorCount(r) == [3, 4])
    let triangle = r.rings.first { $0.count == 3 }!
    #expect(triangle.allSatisfy { max($0.side.a.0, $0.side.b.0, $0.side.at(0.5).0) <= 80 + 1e-9 })
    // The curve that stays knows which part of its side it is.
    let s = r.rings.joined().first { $0.side.h != nil }!
    let (t0, t1) = (s.sources[0].t0, s.sources[0].t1)
    #expect(max(t0, t1) == 1 && ptDist(back.at(min(t0, t1)), (80, 80)) < 1e-9, "\(t0) \(t1)")
    // One that only stands still for a moment is whole.
    #expect(OutlineSide.curve((0, 40), (10, 0), (0, 40), (10, 0)).folds().isEmpty)
    #expect(OutlineSide.curve((0, 0), (10, 0), (20, 0), (30, 0)).folds().isEmpty)
}

@Test func aSharpTipHasNoAnchorBesideIt() {
    // Both curves come to 40,90 in one direction, and are nearer to each other
    // than a hundredth of a thousandth at first.
    let r = beside(.evenOdd([[
        .curve((0, 100), (100, 10), (70, 60), (40, 90)), .curve((40, 90), (80, 50), (60, 20), (70, 50)),
        .line((70, 50), (120, 100)), .line((120, 100), (0, 100)),
    ]]))
    let near = anchors(r).joined().filter { ptDist($0, (40, 90)) < 1 }
    #expect(!near.isEmpty && near.allSatisfy { $0 == (40, 90) }, "\(near)")
}
