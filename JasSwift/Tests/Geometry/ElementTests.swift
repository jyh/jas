import Foundation
import Testing
@testable import JasLib

@Test func colorDefaults() {
    let c = Color(r: 1.0, g: 0.0, b: 0.0)
    #expect(c.alpha == 1.0)
}

@Test func strokeDefaults() {
    let s = Stroke(color: Color(r: 0, g: 0, b: 0))
    #expect(s.width == 1.0)
    #expect(s.linecap == .butt)
    #expect(s.linejoin == .miter)
}

@Test func transformIdentity() {
    let t = Transform()
    #expect(t.a == 1 && t.d == 1 && t.e == 0)
}

@Test func transformTranslate() {
    let t = Transform.translate(10, 20)
    #expect(t.e == 10)
    #expect(t.f == 20)
}

@Test func transformScale() {
    let t = Transform.scale(2, 3)
    #expect(t.a == 2)
    #expect(t.d == 3)
}

@Test func transformRotate() {
    let t = Transform.rotate(90)
    #expect(abs(t.a) < 1e-10)
    #expect(abs(t.b - 1.0) < 1e-10)
}

@Test func lineBounds() {
    let ln = Line(x1: 0, y1: 0, x2: 10, y2: 20)
    let b = ln.bounds
    #expect(b.x == 0 && b.y == 0 && b.width == 10 && b.height == 20)
}

// MARK: - Element.geometricBounds
// Align reads geometricBounds (stroke-exclusive) when Use Preview
// Bounds is off, the default per ALIGN.md §Bounding box selection.

@Test func geometricBoundsIgnoresStrokeInflationOnLine() {
    let ln = Line(x1: 0, y1: 0, x2: 50, y2: 50,
                  stroke: Stroke(color: Color(r: 0, g: 0, b: 0), width: 2.0))
    let e = Element.line(ln)
    let b = e.geometricBounds
    #expect(b.x == 0 && b.y == 0 && b.width == 50 && b.height == 50)
}

@Test func geometricBoundsRect() {
    let r = Rect(x: 10, y: 20, width: 30, height: 40)
    let e = Element.rect(r)
    let b = e.geometricBounds
    #expect(b.x == 10 && b.y == 20 && b.width == 30 && b.height == 40)
}

@Test func geometricBoundsCircle() {
    let c = Ellipse(cx: 50, cy: 50, rx: 20, ry: 20)
    let e = Element.ellipse(c)
    let b = e.geometricBounds
    #expect(b.x == 30 && b.y == 30 && b.width == 40 && b.height == 40)
}

@Test func geometricBoundsEllipse() {
    let el = Ellipse(cx: 50, cy: 50, rx: 30, ry: 15)
    let e = Element.ellipse(el)
    let b = e.geometricBounds
    #expect(b.x == 20 && b.y == 35 && b.width == 60 && b.height == 30)
}

/// A member is boxed where it is drawn: the second wears a quarter turn and lies
/// at (40, 0)-(50, 20), not at its stored (0, 0)-(20, 10).
@Test func geometricBoundsGroupHoldsATurnedMemberWhereItIsDrawn() {
    let turned = Element.rect(Rect(x: 0, y: 0, width: 20, height: 10,
                                   transform: Transform(a: 0, b: 1, c: -1, d: 0, e: 50, f: 0)))
    let g = Element.group(Group(children: [.rect(Rect(x: 0, y: 0, width: 10, height: 10)), turned]))
    #expect(g.geometricBounds == (x: 0, y: 0, width: 50, height: 20))
}

@Test func geometricBoundsGroupUnionsChildrenWithoutInflation() {
    let c1 = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let c2 = Element.rect(Rect(x: 20, y: 20, width: 10, height: 10))
    let g = Group(children: [c1, c2])
    let e = Element.group(g)
    let b = e.geometricBounds
    #expect(b.x == 0 && b.y == 0 && b.width == 30 && b.height == 30)
}

@Test func geometricBoundsMatchesBoundsForUnstrokedShapes() {
    let c = Ellipse(cx: 50, cy: 50, rx: 20, ry: 20)
    let e = Element.ellipse(c)
    let g = e.geometricBounds
    let p = e.bounds
    #expect(g.x == p.x && g.y == p.y && g.width == p.width && g.height == p.height)
}

@Test func geometricBoundsNarrowerThanPreviewForStrokedLine() {
    let ln = Line(x1: 0, y1: 0, x2: 50, y2: 50,
                  stroke: Stroke(color: Color(r: 0, g: 0, b: 0), width: 4.0))
    let e = Element.line(ln)
    let g = e.geometricBounds
    let p = e.bounds
    #expect(p.width > g.width)
    #expect(p.height > g.height)
}

@Test func lineReversed() {
    let ln = Line(x1: 10, y1: 20, x2: 0, y2: 0)
    let b = ln.bounds
    #expect(b.x == 0 && b.y == 0 && b.width == 10 && b.height == 20)
}

@Test func rectBounds() {
    let r = Rect(x: 5, y: 10, width: 100, height: 50)
    let b = r.bounds
    #expect(b.x == 5 && b.y == 10 && b.width == 100 && b.height == 50)
}

@Test func rectRounded() {
    let r = Rect(x: 0, y: 0, width: 10, height: 10, rx: 2, ry: 2)
    #expect(r.rx == 2 && r.ry == 2)
}

@Test func circleBounds() {
    let c = Ellipse(cx: 50, cy: 50, rx: 25, ry: 25)
    let b = c.bounds
    #expect(b.x == 25 && b.y == 25 && b.width == 50 && b.height == 50)
}

@Test func circleWithFillAndStroke() {
    let c = Ellipse(cx: 50, cy: 50, rx: 25, ry: 25,
                      fill: Fill(color: Color(r: 0, g: 1, b: 0)),
                      stroke: Stroke(color: Color(r: 0, g: 0, b: 0), width: 3.0))
    #expect(c.fill?.color.toRgba().1 == 1.0)
    #expect(c.stroke?.width == 3.0)
}

@Test func ellipseBounds() {
    let e = Ellipse(cx: 50, cy: 50, rx: 25, ry: 15)
    let b = e.bounds
    #expect(b.x == 25 && b.y == 35 && b.width == 50 && b.height == 30)
}

@Test func ellipseWithFillAndStroke() {
    let e = Ellipse(cx: 50, cy: 50, rx: 25, ry: 15,
                       fill: Fill(color: Color(r: 0, g: 0, b: 1)),
                       stroke: Stroke(color: Color(r: 1, g: 1, b: 1), linecap: .square))
    #expect(e.fill?.color.toRgba().2 == 1.0)
    #expect(e.stroke?.linecap == .square)
}

@Test func polylineBounds() {
    let pl = Polyline(points: [(0, 0), (10, 5), (20, 0)])
    let b = pl.bounds
    #expect(b.x == 0 && b.y == 0 && b.width == 20 && b.height == 5)
}

@Test func emptyPolylineBounds() {
    let pl = Polyline(points: [])
    let b = pl.bounds
    #expect(b.x == 0 && b.y == 0 && b.width == 0 && b.height == 0)
}

@Test func polygonBounds() {
    let pg = Polygon(points: [(0, 0), (10, 0), (5, 10)])
    let b = pg.bounds
    #expect(b.x == 0 && b.y == 0 && b.width == 10 && b.height == 10)
}

@Test func emptyPolygonBounds() {
    let pg = Polygon(points: [])
    let b = pg.bounds
    #expect(b.x == 0 && b.y == 0 && b.width == 0 && b.height == 0)
}

@Test func pathBounds() {
    let p = Path(d: [.moveTo(0, 0), .lineTo(10, 20), .lineTo(5, 15), .closePath], fillRule: .nonzero)
    let b = p.bounds
    #expect(b.x == 0 && b.y == 0 && b.width == 10 && b.height == 20)
}

@Test func pathCubicBezier() {
    let p = Path(d: [.moveTo(0, 0), .curveTo(x1: 5, y1: 10, x2: 15, y2: 10, x: 20, y: 0)], fillRule: .nonzero)
    let b = p.bounds
    #expect(b.x == 0 && b.width == 20)
}

@Test func pathSmoothCurveTo() {
    let p = Path(d: [.moveTo(0, 0), .curveTo(x1: 1, y1: 2, x2: 3, y2: 4, x: 5, y: 6), .smoothCurveTo(x2: 8, y2: 9, x: 10, y: 12)], fillRule: .nonzero)
    let b = p.bounds
    #expect(b.x == 0 && b.width == 10 && b.height == 12)
}

@Test func pathQuadTo() {
    let p = Path(d: [.moveTo(0, 0), .quadTo(x1: 5, y1: 10, x: 10, y: 0)], fillRule: .nonzero)
    let b = p.bounds
    #expect(b.x == 0 && b.width == 10)
}

@Test func pathSmoothQuadTo() {
    let p = Path(d: [.moveTo(0, 0), .quadTo(x1: 5, y1: 10, x: 10, y: 0), .smoothQuadTo(20, 5)], fillRule: .nonzero)
    let b = p.bounds
    #expect(b.x == 0 && b.width == 20)
}

@Test func pathArcTo() {
    // Semicircle from (0,0) to (50,0), r=25: bulges 25 units off the chord
    // (extrema-aware bounds; endpoint-only would give height 0).
    let p = Path(d: [.moveTo(0, 0), .arcTo(rx: 25, ry: 25, rotation: 0, largeArc: true, sweep: false, x: 50, y: 0)], fillRule: .nonzero)
    let b = p.bounds
    #expect(b.x == 0 && b.width == 50)
    #expect(abs(b.y - 0) < 1e-9 && abs(b.height - 25) < 1e-9)
}

@Test func pathEmpty() {
    let p = Path(d: [], fillRule: .nonzero)
    let b = p.bounds
    #expect(b.x == 0 && b.y == 0 && b.width == 0 && b.height == 0)
}

@Test func pathWithFillAndStroke() {
    let fill = Fill(color: Color(r: 1, g: 0, b: 0))
    let stroke = Stroke(color: Color(r: 0, g: 0, b: 0), width: 2.0, linecap: .round)
    let p = Path(d: [.moveTo(0, 0), .lineTo(10, 10), .closePath], fill: fill, stroke: stroke, fillRule: .nonzero)
    #expect(p.fill?.color.toRgba().0 == 1.0)
    #expect(p.stroke?.width == 2.0)
    #expect(p.stroke?.linecap == .round)
}

@Test func textBounds() {
    let t = Text(x: 10, y: 30, content: "Hello")
    let b = t.bounds
    #expect(b.x == 10)
    #expect(b.y == 30)  // y is the top of the layout box
    #expect(b.width > 0)
    #expect(b.height == 16)
}

@Test func textAttributes() {
    let t = Text(x: 0, y: 0, content: "Hi", fontFamily: "monospace", fontSize: 24.0)
    #expect(t.fontFamily == "monospace")
    #expect(t.fontSize == 24.0)
}

@Test func groupBounds() {
    let r = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let e = Element.ellipse(Ellipse(cx: 100, cy: 100, rx: 5, ry: 5))
    let g = Group(children: [r, e])
    let b = g.bounds
    #expect(b.x == 0 && b.y == 0 && b.width == 105 && b.height == 105)
}

@Test func groupEmpty() {
    let g = Group(children: [])
    let b = g.bounds
    #expect(b.x == 0 && b.y == 0 && b.width == 0 && b.height == 0)
}

@Test func nestedGroup() {
    let inner = Element.group(Group(children: [.rect(Rect(x: 10, y: 10, width: 5, height: 5))]))
    let outer = Group(children: [.rect(Rect(x: 0, y: 0, width: 1, height: 1)), inner])
    let b = outer.bounds
    #expect(b.x == 0 && b.y == 0 && b.width == 15 && b.height == 15)
}

@Test func groupWithTransform() {
    let g = Group(children: [.rect(Rect(x: 0, y: 0, width: 10, height: 10))],
                     transform: .translate(100, 200))
    #expect(g.transform != nil)
    #expect(g.transform?.e == 100)
}

@Test func elementOpacity() {
    let r = Rect(x: 0, y: 0, width: 10, height: 10, opacity: 0.5)
    #expect(r.opacity == 0.5)
}

@Test func elementBoundsDispatch() {
    let pathEl = Element.path(Path(d: [.moveTo(0, 0), .lineTo(10, 10)], fillRule: .nonzero))
    let rectEl = Element.rect(Rect(x: 5, y: 5, width: 20, height: 20))
    #expect(pathEl.bounds.x == 0 && pathEl.bounds.width == 10)
    #expect(rectEl.bounds.x == 5 && rectEl.bounds.width == 20)
}

@Test func groupAllElementTypes() {
    let children: [Element] = [
        .line(Line(x1: 0, y1: 0, x2: 10, y2: 10)),
        .rect(Rect(x: 0, y: 0, width: 20, height: 20)),
        .ellipse(Ellipse(cx: 50, cy: 50, rx: 10, ry: 10)),
        .ellipse(Ellipse(cx: 50, cy: 50, rx: 10, ry: 5)),
        .polyline(Polyline(points: [(0, 0), (10, 10)])),
        .polygon(Polygon(points: [(0, 0), (10, 0), (5, 10)])),
        .path(Path(d: [.moveTo(0, 0), .lineTo(10, 10)], fillRule: .nonzero)),
        .text(Text(x: 0, y: 20, content: "test")),
    ]
    let g = Group(children: children)
    let b = g.bounds
    #expect(b.x == 0 && b.y == 0 && b.width > 0 && b.height > 0)
}

@Test func deeplyNestedGroups() {
    let inner = Group(children: [.rect(Rect(x: 10, y: 10, width: 5, height: 5))])
    let mid = Group(children: [.rect(Rect(x: 0, y: 0, width: 1, height: 1)), .group(inner)])
    let outer = Group(children: [.rect(Rect(x: 20, y: 20, width: 3, height: 3)), .group(mid)])
    let b = outer.bounds
    #expect(b.x == 0 && b.y == 0 && b.width == 23 && b.height == 23)
}

@Test func layerDefaultName() {
    // After the Layer.name → common-name merge, Layer.name defaults
    // to nil (unnamed); display-time callers fall back to "Layer N".
    let layer = Layer(children: [.rect(Rect(x: 0, y: 0, width: 10, height: 10))])
    #expect(layer.name == nil)
}

@Test func layerCustomName() {
    let layer = Layer(name: "Background", children: [.rect(Rect(x: 0, y: 0, width: 10, height: 10))])
    #expect(layer.name == "Background")
}

@Test func layerBounds() {
    let layer = Layer(name: "Shapes", children: [
        .rect(Rect(x: 0, y: 0, width: 10, height: 10)),
        .ellipse(Ellipse(cx: 50, cy: 50, rx: 5, ry: 5)),
    ])
    let b = layer.bounds
    #expect(b.x == 0 && b.y == 0 && b.width == 55 && b.height == 55)
}

@Test func layerEmpty() {
    let layer = Layer(name: "Empty", children: [])
    let b = layer.bounds
    #expect(b.x == 0 && b.y == 0 && b.width == 0 && b.height == 0)
}

@Test func layerBoundsDispatch() {
    let layer = Element.layer(Layer(name: "Test", children: [.rect(Rect(x: 5, y: 5, width: 20, height: 20))]))
    #expect(layer.bounds.x == 5 && layer.bounds.width == 20)
}

// MARK: - Path offset tests

private let straightPath: [PathCommand] = [.moveTo(0, 0), .lineTo(100, 0)]

@Test func pointAtOffsetStart() {
    let (x, y) = pathPointAtOffset(straightPath, t: 0.0)
    #expect(abs(x) < 1e-6)
    #expect(abs(y) < 1e-6)
}

@Test func pointAtOffsetEnd() {
    let (x, y) = pathPointAtOffset(straightPath, t: 1.0)
    #expect(abs(x - 100) < 1e-6)
    #expect(abs(y) < 1e-6)
}

@Test func pointAtOffsetMidpoint() {
    let (x, y) = pathPointAtOffset(straightPath, t: 0.5)
    #expect(abs(x - 50) < 1e-6)
    #expect(abs(y) < 1e-6)
}

@Test func pointAtOffsetClampedBelow() {
    let (x, y) = pathPointAtOffset(straightPath, t: -1.0)
    #expect(abs(x) < 1e-6)
    #expect(abs(y) < 1e-6)
}

@Test func pointAtOffsetClampedAbove() {
    let (x, y) = pathPointAtOffset(straightPath, t: 2.0)
    #expect(abs(x - 100) < 1e-6)
    #expect(abs(y) < 1e-6)
}

@Test func pointAtOffsetMultiSegment() {
    let lPath: [PathCommand] = [.moveTo(0, 0), .lineTo(100, 0), .lineTo(100, 100)]
    let (x, y) = pathPointAtOffset(lPath, t: 0.5)
    #expect(abs(x - 100) < 1.0)
    #expect(abs(y) < 1.0)
}

@Test func closestOffsetOnLine() {
    let off = pathClosestOffset(straightPath, px: 50, py: 0)
    #expect(abs(off - 0.5) < 0.01)
}

@Test func closestOffsetStart() {
    let off = pathClosestOffset(straightPath, px: -10, py: 0)
    #expect(abs(off) < 0.01)
}

@Test func closestOffsetEnd() {
    let off = pathClosestOffset(straightPath, px: 200, py: 0)
    #expect(abs(off - 1.0) < 0.01)
}

@Test func closestOffsetPerpendicular() {
    let off = pathClosestOffset(straightPath, px: 50, py: 30)
    #expect(abs(off - 0.5) < 0.01)
}

@Test func distanceToPointOnPath() {
    let d = pathDistanceToPoint(straightPath, px: 50, py: 0)
    #expect(d < 1e-6)
}

@Test func distanceToPointPerpendicular() {
    let d = pathDistanceToPoint(straightPath, px: 50, py: 30)
    #expect(abs(d - 30) < 1e-6)
}

/// Row 821: a move draws nothing, so the jump between two pieces is 0 long and no part of
/// the path.
private let twoPieces: [PathCommand] = [.moveTo(15, 30), .lineTo(60, 30), .moveTo(15, 80), .lineTo(60, 80)]

@Test func aPathInPiecesIsAsLongAsItsPieces() {
    #expect(pathLength(twoPieces) == 90)
    #expect(pathLength([.moveTo(200, 5)] + twoPieces + [.moveTo(0, 0)]) == 90)
    #expect(pathLength([.moveTo(1, 1), .moveTo(9, 9)]) == 0)
    #expect(pathLength([]) == 0)
    // A close goes back to where its own piece begins, not to the first point of all.
    #expect(pathLength([.moveTo(200, 5), .lineTo(210, 5), .moveTo(0, 0), .lineTo(30, 0), .lineTo(30, 40), .closePath]) == 130)
    // An arc and the two smooth curves are each taken as a line; a path may begin with one.
    let short: [PathCommand] = [.moveTo(0, 0), .arcTo(rx: 9, ry: 9, rotation: 0, largeArc: false, sweep: false, x: 30, y: 0),
                                .smoothCurveTo(x2: 9, y2: 9, x: 30, y: 40), .smoothQuadTo(0, 40)]
    #expect(pathLength(short) == 100)
    #expect(pathLength(Array(short[2...])) == 30)
}

@Test func aShareOfAPathInPiecesIsAPointOfAPiece() {
    for d in [twoPieces, [.moveTo(200, 5)] + twoPieces + [.moveTo(0, 0)]] {
        for (t, x, y) in [(-1.0, 15.0, 30.0), (0, 15, 30), (0.25, 37.5, 30), (0.5, 60, 30), (0.75, 37.5, 80), (1, 60, 80), (2, 60, 80)] {
            let got = pathPointAtOffset(d, t: t)
            #expect(got.0 == x && got.1 == y, "\(t): \(got)")
        }
    }
    // A path that draws nothing is its first point, and turns nothing.
    for (d, x, y) in [([], 0.0, 0.0), ([.moveTo(3, 4)], 3, 4), ([.moveTo(3, 4), .moveTo(9, 9)], 3, 4)] as [([PathCommand], Double, Double)] {
        let got = PathWalk(d).at(0.5)
        #expect(got.x == x && got.y == y && got.angle == 0, "\(d): \(got)")
    }
}

/// Row 826: a curve is turned as it goes, not as the short line that stands for it. The
/// handles stand at equal steps across, so how far across a place is says where on the curve
/// it is, and how the curve goes there.
@Test func aCurveIsTurnedByItsOwnDirection() {
    let turn = { (d: [PathCommand], share: Double) in let walk = PathWalk(d); return walk.at(share * walk.total) }
    let quad: [PathCommand] = [.moveTo(0, 50), .quadTo(x1: 40, y1: 0, x: 80, y: 50)]
    let cubic: [PathCommand] = [.moveTo(0, 80), .curveTo(x1: 40, y1: 10, x2: 80, y2: 40, x: 120, y: 20)]
    for i in -5...105 {
        let share = Double(i) / 100
        let q = turn(quad, share), a = q.x / 80
        #expect(abs(q.angle - atan2(-50 * (1 - a) + 50 * a, 40)) < 1e-9, "\(share): \(q)")
        let c = turn(cubic, share), t = c.x / 120, mt = 1 - t
        let goes: Double = -70 * mt * mt + 60 * mt * t - 20 * t * t
        #expect(abs(c.angle - atan2(goes, 40)) < 3e-3, "\(share): \(c)")
    }
    // The same two curves with across and down exchanged.
    let quadDown: [PathCommand] = [.moveTo(50, 0), .quadTo(x1: 0, y1: 40, x: 50, y: 80)]
    let cubicDown: [PathCommand] = [.moveTo(80, 0), .curveTo(x1: 10, y1: 40, x2: 40, y2: 80, x: 20, y: 120)]
    for i in -5...105 {
        let share = Double(i) / 100
        let q = turn(quadDown, share), a = q.y / 80
        #expect(abs(q.angle - atan2(40, -50 * (1 - a) + 50 * a)) < 1e-9, "\(share): \(q)")
        let c = turn(cubicDown, share), t = c.y / 120, mt = 1 - t
        let goes: Double = -70 * mt * mt + 60 * mt * t - 20 * t * t
        #expect(abs(c.angle - atan2(40, goes)) < 3e-3, "\(share): \(c)")
    }
    // A curve whose handles are on its own points stands still there, and goes on to the other.
    let still: [PathCommand] = [.moveTo(10, 20), .curveTo(x1: 10, y1: 20, x2: 40, y2: 60, x: 40, y: 60)]
    for share in [0, 0.3, 1] { #expect(abs(turn(still, share).angle - atan2(40, 30)) < 1e-9, "\(share)") }
}

/// Row 828: a curve right after a close, with no move between them, begins where the closed
/// piece began, as it is drawn.
@Test func aCurveRightAfterACloseBeginsWhereItsPieceBegan() {
    let d: [PathCommand] = [.moveTo(0, 0), .lineTo(30, 0), .lineTo(30, 40), .closePath, .quadTo(x1: 0, y1: -20, x: 0, y: -40),
                            .closePath, .curveTo(x1: 10, y1: 0, x2: 20, y2: 0, x: 30, y: 0)]
    #expect(abs(pathLength(d) - 230) < 1e-9)
}

@Test func noPointOfTheJumpIsNear() {
    #expect(abs(pathClosestOffset(twoPieces, px: 38, py: 52) - 23.0 / 90) < 1e-9)
    #expect(abs(pathClosestOffset(twoPieces, px: 38, py: 58) - 68.0 / 90) < 1e-9)
    #expect(abs(pathDistanceToPoint(twoPieces, px: 37.5, py: 55) - 25) < 1e-9)
    #expect(abs(pathClosestOffset(twoPieces, px: 37.5, py: 55) - 0.25) < 1e-9, "as near to both: the first")
    // Off the two ends of the path the end itself is the nearest.
    #expect(pathClosestOffset(twoPieces, px: 0, py: 30) == 0 && pathDistanceToPoint(twoPieces, px: 0, py: 30) == 15)
    #expect(pathClosestOffset(twoPieces, px: 70, py: 80) == 1 && pathDistanceToPoint(twoPieces, px: 70, py: 80) == 10)
    #expect(pathClosestOffset([.moveTo(3, 4)], px: 0, py: 0) == 0 && pathDistanceToPoint([.moveTo(3, 4), .moveTo(0, 1)], px: 0, py: 0) == .infinity)
    #expect(pathDistanceToPoint([.moveTo(3, 4)], px: 0, py: 0) == 5 && pathDistanceToPoint([], px: 0, py: 0) == .infinity)
}

// MARK: - Color conversion tests

@Test func colorRgbIdentity() {
    let c = Color(r: 0.5, g: 0.3, b: 0.7, a: 0.8)
    let (r, g, b, a) = c.toRgba()
    #expect(abs(r - 0.5) < 1e-10)
    #expect(abs(g - 0.3) < 1e-10)
    #expect(abs(b - 0.7) < 1e-10)
    #expect(abs(a - 0.8) < 1e-10)
}

@Test func colorAlphaProperty() {
    #expect(Color(r: 1, g: 0, b: 0, a: 0.5).alpha == 0.5)
    #expect(Color.hsb(h: 120, s: 1, b: 1, a: 0.3).alpha == 0.3)
    #expect(Color.cmyk(c: 0, m: 1, y: 1, k: 0, a: 0.7).alpha == 0.7)
}

@Test func colorBlackWhiteConstants() {
    let (br, bg, bb, ba) = Color.black.toRgba()
    #expect(br == 0 && bg == 0 && bb == 0 && ba == 1)
    let (wr, wg, wb, wa) = Color.white.toRgba()
    #expect(wr == 1 && wg == 1 && wb == 1 && wa == 1)
}

@Test func colorHsbToRgbRed() {
    let c = Color.hsb(h: 0, s: 1, b: 1, a: 1)
    let (r, g, b, _) = c.toRgba()
    #expect(abs(r - 1.0) < 1e-10)
    #expect(abs(g) < 1e-10)
    #expect(abs(b) < 1e-10)
}

@Test func colorHsbToRgbGreen() {
    let c = Color.hsb(h: 120, s: 1, b: 1, a: 1)
    let (r, g, b, _) = c.toRgba()
    #expect(abs(r) < 1e-10)
    #expect(abs(g - 1.0) < 1e-10)
    #expect(abs(b) < 1e-10)
}

@Test func colorHsbToRgbBlue() {
    let c = Color.hsb(h: 240, s: 1, b: 1, a: 1)
    let (r, g, b, _) = c.toRgba()
    #expect(abs(r) < 1e-10)
    #expect(abs(g) < 1e-10)
    #expect(abs(b - 1.0) < 1e-10)
}

@Test func colorHsbGrayscale() {
    let c = Color.hsb(h: 0, s: 0, b: 0.5, a: 1)
    let (r, g, b, _) = c.toRgba()
    #expect(abs(r - 0.5) < 1e-10)
    #expect(abs(g - 0.5) < 1e-10)
    #expect(abs(b - 0.5) < 1e-10)
}

@Test func colorRgbToHsbRoundtrip() {
    let orig = Color(r: 0.8, g: 0.3, b: 0.6, a: 0.9)
    let (h, s, bri, a) = orig.toHsba()
    let back = Color.hsb(h: h, s: s, b: bri, a: a)
    let (r2, g2, b2, a2) = back.toRgba()
    let (r1, g1, b1, a1) = orig.toRgba()
    #expect(abs(r1 - r2) < 1e-10)
    #expect(abs(g1 - g2) < 1e-10)
    #expect(abs(b1 - b2) < 1e-10)
    #expect(abs(a1 - a2) < 1e-10)
}

@Test func colorCmykToRgb() {
    // Pure cyan: c=1,m=0,y=0,k=0 => r=0,g=1,b=1
    let c = Color.cmyk(c: 1, m: 0, y: 0, k: 0, a: 1)
    let (r, g, b, _) = c.toRgba()
    #expect(abs(r) < 1e-10)
    #expect(abs(g - 1.0) < 1e-10)
    #expect(abs(b - 1.0) < 1e-10)
}

@Test func colorCmykBlack() {
    // k=1 => all black
    let c = Color.cmyk(c: 0, m: 0, y: 0, k: 1, a: 1)
    let (r, g, b, _) = c.toRgba()
    #expect(abs(r) < 1e-10)
    #expect(abs(g) < 1e-10)
    #expect(abs(b) < 1e-10)
}

@Test func colorRgbToCmykRoundtrip() {
    let orig = Color(r: 0.8, g: 0.3, b: 0.6, a: 0.9)
    let (c, m, y, k, a) = orig.toCmyka()
    let back = Color.cmyk(c: c, m: m, y: y, k: k, a: a)
    let (r2, g2, b2, a2) = back.toRgba()
    let (r1, g1, b1, a1) = orig.toRgba()
    #expect(abs(r1 - r2) < 1e-10)
    #expect(abs(g1 - g2) < 1e-10)
    #expect(abs(b1 - b2) < 1e-10)
    #expect(abs(a1 - a2) < 1e-10)
}

@Test func colorRgbBlackToCmyk() {
    let (c, m, y, k, _) = Color.black.toCmyka()
    #expect(c == 0 && m == 0 && y == 0 && k == 1)
}

@Test func colorAlphaPreservedHsbRoundtrip() {
    let orig = Color(r: 1, g: 0, b: 0, a: 0.42)
    let (h, s, bri, a) = orig.toHsba()
    #expect(abs(a - 0.42) < 1e-10)
    let back = Color.hsb(h: h, s: s, b: bri, a: a)
    #expect(abs(back.alpha - 0.42) < 1e-10)
}

@Test func colorAlphaPreservedCmykRoundtrip() {
    let orig = Color(r: 0, g: 1, b: 0, a: 0.37)
    let (c, m, y, k, a) = orig.toCmyka()
    #expect(abs(a - 0.37) < 1e-10)
    let back = Color.cmyk(c: c, m: m, y: y, k: k, a: a)
    #expect(abs(back.alpha - 0.37) < 1e-10)
}

@Test func colorHsbIdentity() {
    let c = Color.hsb(h: 200, s: 0.8, b: 0.6, a: 0.5)
    let (h, s, bri, a) = c.toHsba()
    #expect(abs(h - 200) < 1e-10)
    #expect(abs(s - 0.8) < 1e-10)
    #expect(abs(bri - 0.6) < 1e-10)
    #expect(abs(a - 0.5) < 1e-10)
}

@Test func colorCmykIdentity() {
    let c = Color.cmyk(c: 0.1, m: 0.2, y: 0.3, k: 0.4, a: 0.5)
    let (cc, m, y, k, a) = c.toCmyka()
    #expect(abs(cc - 0.1) < 1e-10)
    #expect(abs(m - 0.2) < 1e-10)
    #expect(abs(y - 0.3) < 1e-10)
    #expect(abs(k - 0.4) < 1e-10)
    #expect(abs(a - 0.5) < 1e-10)
}

// MARK: - withFill / withStroke tests

@Test func withFillSetsRectFill() {
    let elem = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let fill = Fill(color: Color(r: 1, g: 0, b: 0))
    let result = withFill(elem, fill: fill)
    if case .rect(let r) = result {
        #expect(r.fill == fill)
    } else {
        Issue.record("Expected Rect element")
    }
}

@Test func withFillOnLineIsNoop() {
    let stroke = Stroke(color: .black, width: 2.0)
    let elem = Element.line(Line(x1: 0, y1: 0, x2: 10, y2: 10, stroke: stroke))
    let fill = Fill(color: Color(r: 1, g: 0, b: 0))
    let result = withFill(elem, fill: fill)
    #expect(result == elem)
}

@Test func withStrokeSetsPathStroke() {
    let elem = Element.path(Path(d: [.moveTo(0, 0), .lineTo(10, 10)], fillRule: .nonzero))
    let stroke = Stroke(color: Color(r: 0, g: 1, b: 0), width: 3.0)
    let result = withStroke(elem, stroke: stroke)
    if case .path(let p) = result {
        #expect(p.stroke == stroke)
    } else {
        Issue.record("Expected Path element")
    }
}

@Test func withFillOnGroupIsNoop() {
    let inner = Element.rect(Rect(x: 0, y: 0, width: 5, height: 5))
    let elem = Element.group(Group(children: [inner]))
    let fill = Fill(color: Color(r: 1, g: 0, b: 0))
    let result = withFill(elem, fill: fill)
    #expect(result == elem)
}

// MARK: - Color hex conversion tests

@Test func colorToHexBlack() {
    #expect(Color.black.toHex() == "000000")
}

@Test func colorToHexRed() {
    let c = Color(r: 1, g: 0, b: 0)
    #expect(c.toHex() == "ff0000")
}

@Test func colorFromHexValid() {
    let c = Color.fromHex("ff8000")
    #expect(c != nil)
    if let c = c {
        let (r, g, b, _) = c.toRgba()
        #expect(abs(r - 1.0) < 0.01)
        #expect(abs(g - 0.502) < 0.01)
        #expect(abs(b) < 0.01)
    }
}

/// `UInt32(_:radix:)` alone takes a plus sign, so six letters with a sign were a colour.
@Test func aHexColourIsHexDigitsOnly() {
    for word in ["+1+1+1", "+12ab3", "#+12ab3", "12zz34", "-12ab3", "0x12ab", "1 2 3a", "\u{0661}\u{0662}\u{0663}\u{0664}\u{0665}\u{0666}"] {
        #expect(Color.fromHex(word) == nil, "fromHex of \(word)")
        #expect(parseHex(word) == (0, 0, 0), "parseHex of \(word)")
    }
    #expect(Color.fromHex("#12aB34")?.toHex() == "12ab34", "the control")
}

@Test func colorFromHexInvalidReturnsNil() {
    #expect(Color.fromHex("xyz") == nil)
    #expect(Color.fromHex("12345") == nil)
    #expect(Color.fromHex("") == nil)
}

@Test func colorHexRoundtrip() {
    let orig = Color(r: 0.2, g: 0.6, b: 0.8)
    let hex = orig.toHex()
    let back = Color.fromHex(hex)
    #expect(back != nil)
    if let back = back {
        let (r1, g1, b1, _) = orig.toRgba()
        let (r2, g2, b2, _) = back.toRgba()
        #expect(abs(r1 - r2) < 0.01)
        #expect(abs(g1 - g2) < 0.01)
        #expect(abs(b1 - b2) < 0.01)
    }
}

// MARK: - BlendMode

@Test func blendModeHasSixteenCases() {
    #expect(BlendMode.allCases.count == 16)
}

@Test func blendModeContainsAllExpectedCases() {
    let expected: [BlendMode] = [
        .normal,
        .darken, .multiply, .colorBurn,
        .lighten, .screen, .colorDodge,
        .overlay, .softLight, .hardLight,
        .difference, .exclusion,
        .hue, .saturation, .color, .luminosity,
    ]
    for m in expected {
        #expect(BlendMode.allCases.contains(m))
    }
}

@Test func blendModeRawValuesAreSnakeCase() {
    // Cross-language JSON equivalence: raw values must match opacity.yaml
    // mode ids and Rust's serde snake_case rename.
    #expect(BlendMode.normal.rawValue == "normal")
    #expect(BlendMode.colorBurn.rawValue == "color_burn")
    #expect(BlendMode.colorDodge.rawValue == "color_dodge")
    #expect(BlendMode.softLight.rawValue == "soft_light")
    #expect(BlendMode.hardLight.rawValue == "hard_light")
    #expect(BlendMode.luminosity.rawValue == "luminosity")
}

@Test func blendModeRoundTripThroughRawValue() {
    for m in BlendMode.allCases {
        let raw = m.rawValue
        let back = BlendMode(rawValue: raw)
        #expect(back == m)
    }
}

@Test func blendModeInvalidRawValueReturnsNil() {
    #expect(BlendMode(rawValue: "not_a_mode") == nil)
    #expect(BlendMode(rawValue: "") == nil)
    #expect(BlendMode(rawValue: "ColorBurn") == nil)  // wrong case
}

// MARK: - Mask (Phase 3a storage)

@Test func elementDefaultMaskIsNil() {
    let r = Rect(x: 0, y: 0, width: 10, height: 10)
    #expect(r.mask == nil)
    let ln = Line(x1: 0, y1: 0, x2: 10, y2: 10)
    #expect(ln.mask == nil)
    let g = Group(children: [])
    #expect(g.mask == nil)
    let l = Layer(name: "L", children: [])
    #expect(l.mask == nil)
}

@Test func maskDefaultsClipTrueLinkedTrueDisabledFalse() {
    let subtree = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let m = Mask(subtreeElement: subtree)
    #expect(m.clip == true)
    #expect(m.invert == false)
    #expect(m.disabled == false)
    #expect(m.linked == true)
    #expect(m.unlinkTransform == nil)
}

@Test func maskSubtreeElementReturnsTheSingleElement() {
    let subtree = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let m = Mask(subtreeElement: subtree)
    #expect(m.subtree.count == 1)
    #expect(m.subtreeElement == subtree)
}

@Test func elementWithMaskPropagatesToAccessor() {
    let subtree = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let m = Mask(subtreeElement: subtree, clip: false, invert: true)
    let r = Rect(x: 0, y: 0, width: 20, height: 20, mask: m)
    let elem = Element.rect(r)
    let back = elem.mask
    #expect(back != nil)
    #expect(back?.clip == false)
    #expect(back?.invert == true)
    #expect(back?.subtreeElement == subtree)
}

// MARK: - Gradient JSON round-trip (Phase 1)

@Test func gradientJsonRoundtripLinear() throws {
    let g = Gradient(
        type: .linear, angle: 45, aspectRatio: 100,
        method: .classic, dither: false, strokeSubMode: .within,
        stops: [
            GradientStop(color: "#ff0000", opacity: 100, location: 0,   midpointToNext: 50),
            GradientStop(color: "#0000ff", opacity: 100, location: 100, midpointToNext: 50),
        ]
    )
    let data = try JSONEncoder().encode(g)
    let parsed = try JSONDecoder().decode(Gradient.self, from: data)
    #expect(parsed == g)
}

@Test func gradientJsonRoundtripRadialMidpointsMethodDither() throws {
    let g = Gradient(
        type: .radial, angle: 0, aspectRatio: 200,
        method: .smooth, dither: true, strokeSubMode: .across,
        stops: [
            GradientStop(color: "#ffff00", opacity: 100, location: 0,   midpointToNext: 30),
            GradientStop(color: "#800080", opacity:  50, location: 50,  midpointToNext: 70),
            GradientStop(color: "#000000", opacity:   0, location: 100, midpointToNext: 50),
        ]
    )
    let data = try JSONEncoder().encode(g)
    let parsed = try JSONDecoder().decode(Gradient.self, from: data)
    #expect(parsed == g)
}

@Test func gradientJsonRoundtripFreeform() throws {
    let g = Gradient(
        type: .freeform, method: .points,
        nodes: [
            GradientNode(x: 0.25, y: 0.25, color: "#ff0000", opacity: 100, spread: 30),
            GradientNode(x: 0.75, y: 0.75, color: "#0000ff", opacity: 100, spread: 25),
        ]
    )
    let data = try JSONEncoder().encode(g)
    let parsed = try JSONDecoder().decode(Gradient.self, from: data)
    #expect(parsed == g)
}

@Test func gradientSerdeFieldNames() throws {
    let g = Gradient()
    let data = try JSONEncoder().encode(g)
    let s = String(data: data, encoding: .utf8)!
    #expect(s.contains("\"type\":\"linear\""))
    #expect(s.contains("\"method\":\"classic\""))
    #expect(s.contains("\"stroke_sub_mode\":\"within\""))
}

@Test func gradientStopDefaultMidpoint() throws {
    // midpoint_to_next defaults to 50 when absent on parse.
    let json = "{\"color\":\"#ff0000\",\"opacity\":100,\"location\":25}"
    let parsed = try JSONDecoder().decode(GradientStop.self, from: json.data(using: .utf8)!)
    #expect(parsed.midpointToNext == 50)
}

// Phase 1b: per-element gradient fields.

@Test func rectFillGradientFieldRoundtrips() {
    let g = Gradient(
        type: .linear, angle: 45, aspectRatio: 100,
        stops: [
            GradientStop(color: "#ff0000", opacity: 100, location: 0,   midpointToNext: 50),
            GradientStop(color: "#0000ff", opacity: 100, location: 100, midpointToNext: 50),
        ]
    )
    let r = Rect(x: 0, y: 0, width: 10, height: 10, fillGradient: g)
    #expect(r.fillGradient == g)
    #expect(r.strokeGradient == nil)
    // Fields not specified at construction default to nil.
    let r2 = Rect(x: 0, y: 0, width: 10, height: 10)
    #expect(r2.fillGradient == nil)
    #expect(r2.strokeGradient == nil)
}

@Test func circleStrokeGradientFieldRoundtrips() {
    let g = Gradient(type: .radial)
    let c = Ellipse(cx: 0, cy: 0, rx: 10, ry: 10, strokeGradient: g)
    #expect(c.strokeGradient == g)
    #expect(c.fillGradient == nil)
}

// MARK: - Stable element identity (id)

/// Stable identity: an element's id survives the canonical test_json
/// round-trip. Mirrors `common_id_round_trips` in the reference
/// implementation.
@Test func commonIdRoundTrips() {
    let elem = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10, id: "e1"))
    let json = elementJson(elem)
    #expect(json.contains("\"id\":\"e1\""), "id should serialize: \(json)")
    let parsedAny = try! JSONSerialization.jsonObject(with: Data(json.utf8))
    let parsed = parseElement(parsedAny)
    #expect(parsed.id == "e1")
}

/// Additive invariant: an id-less element emits no "id" key, so every
/// existing document serializes exactly as before. Mirrors
/// `id_absent_is_byte_identical` in the reference implementation.
@Test func idAbsentIsByteIdentical() {
    let elem = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let json = elementJson(elem)
    #expect(!json.contains("\"id\""), "id-less element must not emit id key: \(json)")
}

// MARK: - S-4: a leading ClosePath is a no-op
//
// Ruled by JYH at the fleet council, 2026-07-27: a ClosePath appearing
// before any point has been established contributes nothing and must not
// emit a point. These pin `flattenPathCommands`; the same six shapes are
// gated cross-port by the `leading_close_*` vectors of
// test_fixtures/algorithms/flatten.json.

/// A path that is nothing but Z flattens to nothing.
/// Before the guard, the close arm appended the uninitialised subpath
/// start and this returned [(0, 0)].
@Test func flattenLeadingCloseAloneEmitsNothing() {
    #expect(flattenPathCommands([.closePath]).isEmpty)
}

/// A leading Z contributes nothing, so a following LineTo is the only
/// point. Before the guard this returned [(0, 0), (5, 5)].
@Test func flattenLeadingCloseThenLineTo() {
    let pts = flattenPathCommands([.closePath, .lineTo(5, 5)])
    #expect(pts.count == 1)
    #expect(pts.first! == (5, 5))
}

/// A leading Z in front of a real subpath: the leading close is a no-op,
/// the trailing close still returns to the MoveTo (4, 1). The MoveTo is
/// deliberately off the origin so the phantom point differs by value as
/// well as by count. Before the guard this returned 5 points led by (0, 0).
@Test func flattenLeadingCloseThenClosedSubpath() {
    let pts = flattenPathCommands([
        .closePath, .moveTo(4, 1), .lineTo(14, 1), .lineTo(14, 11), .closePath,
    ])
    #expect(pts.count == 4)
    #expect(pts.map { [$0.0, $0.1] } == [[4, 1], [14, 1], [14, 11], [4, 1]])
}

/// A leading Z in front of TWO subpaths: each real close still returns to
/// its OWN subpath start. Before the guard this returned 7 points led by
/// (0, 0).
@Test func flattenLeadingCloseMultiSubpath() {
    let pts = flattenPathCommands([
        .closePath,
        .moveTo(3, 2), .lineTo(13, 2), .closePath,
        .moveTo(23, 2), .lineTo(33, 2), .closePath,
    ])
    #expect(pts.map { [$0.0, $0.1] }
            == [[3, 2], [13, 2], [3, 2], [23, 2], [33, 2], [23, 2]])
}

/// SCOPE BOUNDARY, and not a discriminator for the leading-close bug --
/// this already passed before the guard. After M, L a point IS
/// established, so the ruling does not reach the second Z and it still
/// emits the subpath start. Guarding the close on last-point-inequality
/// instead of on emptiness would return 3 points.
@Test func flattenRedundantTrailingCloseStillEmits() {
    let pts = flattenPathCommands([
        .moveTo(2, 3), .lineTo(12, 3), .closePath, .closePath,
    ])
    #expect(pts.map { [$0.0, $0.1] } == [[2, 3], [12, 3], [2, 3], [2, 3]])
}

/// SCOPE BOUNDARY, and likewise not a discriminator for the leading-close
/// bug. One MoveTo has established a point, so the following Z is not a
/// leading close and does emit. Requiring two points before closing would
/// return 1.
@Test func flattenMoveToThenCloseStillEmits() {
    let pts = flattenPathCommands([.moveTo(6, 7), .closePath])
    #expect(pts.map { [$0.0, $0.1] } == [[6, 7], [6, 7]])
}

/// P1.7, RULED 2026-08-21 council: **bounds follow `stroke.align`** — Center
/// inflates by w/2 on each side, Inside not at all, Outside by w.
///
/// Both active ports inflated by w/2 REGARDLESS of alignment, which is exactly
/// right for Center and wrong for the other two — and wrong IDENTICALLY, so the
/// cross-language equivalence law could not see it. A shared defect is
/// invisible to every differential gate this project owns, which is why this
/// arrived as a measurement rather than as a red lane.
///
/// The figures are the board's own table, kept verbatim so the fix is checked
/// against the measurement that found it rather than against itself.
///
/// NO CLOSEDNESS BRANCH, deliberately. `workspace/actions.yaml` says "Inside
/// and outside behave as center on open paths", but no renderer implements that
/// sentence — Inside is drawn by CLIPPING to the path's fill area at 2× width,
/// and canvas implicitly closes an open path for clipping, so an open path's
/// ink is clipped exactly as a closed one's is. Bounds are a claim about where
/// the ink is, so they follow the ink. The stale sentence is flagged for its
/// own ruling rather than silently honoured here.
@Test func boundsFollowStrokeAlignment() {
    func rect(_ align: StrokeAlign) -> Element {
        let stroke = Stroke(color: Color(r: 0, g: 0, b: 0), width: 10, align: align)
        return .rect(Rect(x: 10, y: 20, width: 100, height: 50, stroke: stroke))
    }
    func eq(_ a: BBox, _ b: BBox) -> Bool {
        a.x == b.x && a.y == b.y && a.width == b.width && a.height == b.height
    }
    #expect(eq(rect(.center).bounds, (5, 15, 110, 60)),
            "Center: the stroke straddles the path, so w/2 on each side")
    #expect(eq(rect(.inside).bounds, (10, 20, 100, 50)),
            "Inside: the ink never leaves the path, so no inflation at all")
    #expect(eq(rect(.outside).bounds, (0, 10, 120, 70)),
            "Outside: the whole width lies outside, so w on each side")
}
