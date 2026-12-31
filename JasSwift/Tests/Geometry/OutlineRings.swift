import Foundation
@testable import JasLib

/// What the tests of outlines and live shapes read out of them.

/// The rings of an outline as corners; of straight sides their ends.
func rings(_ o: Outline) -> BoolPolygonSet { o.corners(1e-3) }

/// The area an element shows, asked with a resolver, as corners.
func elementRings(_ e: Element, _ resolver: ElementResolver, _ visiting: inout VisitSet) -> BoolPolygonSet {
    rings(unitedLeaves(leaves(e, nil, resolver, &visiting)))
}

func sameRings(_ a: BoolPolygonSet, _ b: BoolPolygonSet) -> Bool {
    a.count == b.count && zip(a, b).allSatisfy { x, y in
        x.count == y.count && zip(x, y).allSatisfy { $0 == $1 }
    }
}

/// The box around all corners: x, y, width, height.
func ringsBox(_ ps: BoolPolygonSet) -> (Double, Double, Double, Double) {
    let xs = ps.joined().map(\.0), ys = ps.joined().map(\.1)
    guard let x0 = xs.min(), let y0 = ys.min() else { return (0, 0, 0, 0) }
    return (x0, y0, xs.max()! - x0, ys.max()! - y0)
}

/// The numbers of the shapes the outline tests draw.
let quarterHandle = 0.5522847498307933

func outlineRect(_ x: Double, _ y: Double, _ w: Double, _ h: Double) -> Outline {
    Outline(points: [(x, y), (x + w, y), (x + w, y + h), (x, y + h)], rule: .nonzero)
}

func outlineDisc(_ cx: Double, _ cy: Double, _ rx: Double, _ ry: Double) -> Outline {
    let k = quarterHandle
    func p(_ x: Double, _ y: Double) -> Pt { (cx + rx * x, cy + ry * y) }
    return .nonZero([[
        .curve(p(0, -1), p(k, -1), p(1, -k), p(1, 0)),
        .curve(p(1, 0), p(1, k), p(k, 1), p(0, 1)),
        .curve(p(0, 1), p(-k, 1), p(-1, k), p(-1, 0)),
        .curve(p(-1, 0), p(-1, -k), p(-k, -1), p(0, -1)),
    ]])
}
